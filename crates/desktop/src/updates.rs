#[cfg(windows)]
pub(crate) mod windows;

pub(crate) mod pending;

pub enum Prepared {
    Manual(ApplyUpdate),
    Automatic(tempfile::NamedTempFile),
}

pub type ApplyUpdate = Box<dyn FnOnce() -> Result<(), String> + Send>;
#[derive(Clone, Copy, Default)]
pub enum UpdateProgress {
    #[default]
    Connecting,
    Downloading {
        bytes: u64,
        bytes_per_second: u64,
    },
    Verifying,
}
use ring::{digest, signature};

use semver::Version;
use serde_json::Value;
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

const API: &str = "repos/Anerson-Auf/rustymanga/releases";
pub const CURRENT: &str = match option_env!("RUSTYMANGA_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
const LIMIT: usize = 256 * 1024 * 1024;
const KEY: &[u8] = include_bytes!("../../../packaging/windows/update-key.der");

pub fn directory() -> Result<PathBuf, String> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|p| p.to_owned()))
        .filter(|p| {
            cfg!(all(windows, target_arch = "x86_64")) && p.join("update-key.der").is_file()
        })
        .ok_or_else(|| tr!("Run the installed app", "Запустите установленную версию").into())
}
pub fn background_enabled() -> bool {
    std::env::var_os("RUSTYMANGA_NO_UPDATE").is_none() && directory().is_ok()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn state() -> Result<PathBuf, String> {
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .ok_or(tr!("App folder unavailable", "Папка приложения недоступна"))?,
    )
    .join("RustyManga")
    .join("Updates"))
}
pub async fn postpone(version: String) -> Result<(), String> {
    let dir = state()?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::write(dir.join("later"), format!("{version} {}", now() + 86400))
        .await
        .map_err(|e| e.to_string())
}
fn asset(v: &Version) -> String {
    format!("RustyManga-{v}-windows-x64-update.bin")
}
fn newer(tag: &str) -> Result<Option<Version>, String> {
    let v = Version::parse(tag.strip_prefix('v').ok_or(tr!(
        "Version information unavailable",
        "Нет данных о версии"
    ))?)
    .map_err(|_| tr!("Version information unavailable", "Нет данных о версии"))?;
    Ok((v.pre.is_empty()
        && v.build.is_empty()
        && v > Version::parse(CURRENT).expect("package version"))
    .then_some(v))
}
async fn download(
    endpoint: &str,
    max: usize,
    progress: Option<&watch::Sender<UpdateProgress>>,
) -> Result<Vec<u8>, String> {
    let endpoint = endpoint.to_owned();
    let progress = progress.cloned();
    tokio::task::spawn_blocking(move || {
        use std::{
            io::{Read, Seek},
            process::{Command, Stdio},
        };
        let mut file = tempfile::tempfile().map_err(|e| e.to_string())?;
        let mut cmd = Command::new("gh");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .args(["api", "--hostname", "github.com"]);
        if endpoint.contains("/assets/") {
            cmd.args(["-H", "Accept: application/octet-stream"]);
        }
        let mut task = cmd
            .arg(endpoint)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(file.try_clone().map_err(|e| e.to_string())?)
            .spawn()
            .map_err(|_| {
                tr!(
                    "Private releases require GitHub CLI. Sign in with gh auth login.",
                    "Для приватных релизов нужен GitHub CLI и вход через gh auth login"
                )
            })?;
        let start = Instant::now();
        loop {
            let bytes = file.metadata().map_or(0, |m| m.len());
            let cancelled = progress.as_ref().is_some_and(|tx| {
                tx.send(UpdateProgress::Downloading {
                    bytes,
                    bytes_per_second: (bytes as f64 / start.elapsed().as_secs_f64().max(0.1))
                        as u64,
                })
                .is_err()
            });
            if bytes > max as u64
                || start.elapsed() > Duration::from_secs(if max == LIMIT { 300 } else { 20 })
                || cancelled
            {
                let _ = task.kill();
                let _ = task.wait();
                return Err(tr!("Download interrupted", "Загрузка прервана").to_owned());
            }
            if let Some(status) = task.try_wait().map_err(|e| e.to_string())? {
                if !status.success() {
                    return Err(tr!(
                        "Can’t access the release. Check gh auth status",
                        "Нет доступа к релизу. Проверьте gh auth status"
                    )
                    .to_owned());
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        let mut bytes = Vec::new();
        file.rewind()
            .and_then(|_| file.take((max + 1) as u64).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.is_empty() || bytes.len() > max {
            return Err(tr!("Incorrect update size", "Неверный размер обновления").to_string());
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| tr!("Download interrupted", "Загрузка прервана"))?
}
pub async fn check(manual: bool) -> Result<Option<String>, String> {
    directory()?;
    let bytes = download(&format!("{API}/latest"), 2 * 1024 * 1024, None).await?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let metadata: Value = serde_json::from_slice(&bytes)
        .map_err(|_| tr!("Version information unavailable", "Нет данных о версии"))?;
    if metadata["draft"] != false || metadata["prerelease"] != false {
        return Ok(None);
    }
    let Some(v) = newer(metadata["tag_name"].as_str().ok_or(tr!(
        "Version information unavailable",
        "Нет данных о версии"
    ))?)?
    else {
        return Ok(None);
    };
    let assets = metadata["assets"].as_array().ok_or(tr!(
        "Version information unavailable",
        "Нет данных о версии"
    ))?;
    let name = asset(&v);
    for expected in [name.clone(), format!("{name}.sig")] {
        if !assets
            .iter()
            .any(|a| a["name"].as_str() == Some(expected.as_str()) && a["state"] == "uploaded")
        {
            return Err(tr!(
                "This update hasn’t been signed yet",
                "Обновление ещё не подписано"
            )
            .into());
        }
    }
    if !manual
        && let Ok(value) = tokio::fs::read_to_string(state()?.join("later")).await
        && let Some((tag, time)) = value.split_once(' ')
        && tag == v.to_string()
        && time.parse::<u64>().unwrap_or_default() > now()
    {
        return Ok(None);
    }
    Ok(Some(v.to_string()))
}
fn verify(v: &Version, key: &[u8], data: &[u8], sig: &[u8]) -> Result<(), String> {
    if key != KEY {
        return Err(tr!("Update key mismatch", "Не совпадает ключ обновлений").into());
    }
    let hash = digest::digest(&digest::SHA256, data);
    let hex: String = hash
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let payload = format!("RustyManga/windows-x64/app/{v}/{hex}");
    signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, key)
        .verify(payload.as_bytes(), sig)
        .map_err(|_| tr!("Invalid update signature", "Неверная подпись обновления").into())
}
pub async fn prepare(
    version: String,
    progress: watch::Sender<UpdateProgress>,
    automatic: Option<PathBuf>,
) -> Result<Prepared, String> {
    let dir = directory()?;
    use tokio::io::AsyncReadExt;
    let mut key = Vec::new();
    tokio::fs::File::open(dir.join("update-key.der"))
        .await
        .map_err(|e| e.to_string())?
        .take(4097)
        .read_to_end(&mut key)
        .await
        .map_err(|e| e.to_string())?;
    if key.len() > 4096 {
        return Err(tr!("Invalid update signature", "Неверная подпись обновления").into());
    }
    let v = newer(&format!("v{version}"))?.ok_or(tr!(
        "Version information unavailable",
        "Нет данных о версии"
    ))?;
    let bytes = download(&format!("{API}/tags/v{v}"), 2 << 20, None).await?;
    let metadata: Value = serde_json::from_slice(&bytes)
        .map_err(|_| tr!("Release details unavailable", "Нет описания релиза"))?;
    let find = |name: &str| -> Result<String, String> {
        let row = metadata["assets"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|x| x["name"] == name && x["state"] == "uploaded")
            })
            .ok_or(tr!(
                "This update hasn’t been signed yet",
                "Обновление ещё не подписано"
            ))?;
        Ok(format!(
            "{API}/assets/{}",
            row["id"]
                .as_u64()
                .ok_or(tr!("Missing file ID", "Нет ID файла"))?
        ))
    };
    let name = asset(&v);
    let sig = download(&find(&format!("{name}.sig"))?, 1024, None).await?;
    let data = download(&find(&name)?, LIMIT, Some(&progress)).await?;
    progress
        .send(UpdateProgress::Verifying)
        .map_err(|_| tr!("Download canceled", "Загрузка отменена"))?;
    tokio::task::spawn_blocking(move || {
        verify(&v, &key, &data, &sig)?;
        if let Some(base) = automatic {
            return pending::write(&base, &v, &sig, &data)
                .map(Prepared::Automatic)
                .map_err(|e| e.to_string());
        }
        #[cfg(windows)]
        return windows::stage(dir, v, &data, &sig)
            .map(Prepared::Manual)
            .map_err(|e| e.to_string());
        #[cfg(not(windows))]
        Err::<Prepared, String>(tr!("Windows only", "Только Windows").into())
    })
    .await
    .map_err(|_| tr!("Verification interrupted", "Проверка прервана"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stable_newer_tags() {
        assert_eq!(newer(&format!("v{CURRENT}")).unwrap(), None);
        assert!(newer("v999.0.0-beta.1").unwrap().is_none());
        assert!(newer("v999.0.0/other").is_err());
        assert!(newer("v999.0.0").unwrap().is_some());
    }
    #[test]
    fn accepts_only_the_exact_payload_signed_by_release_ps1() {
        let version = Version::new(0, 0, 0);
        let fixture = b"RustyManga verification fixture";
        let sig = include_bytes!("updates/fixture.sig");
        verify(&version, KEY, fixture, sig).unwrap();
        assert!(verify(&version, KEY, b"tampered", sig).is_err());
        assert!(verify(&Version::new(0, 0, 1), KEY, fixture, sig).is_err());
    }
    #[test]
    fn refuses_unsigned_executable() {
        assert!(verify(&Version::new(1, 2, 3), KEY, b"exe", &[]).is_err());
    }
}
