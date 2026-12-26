use domain::SearchResult;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
const MAX_PAGE: u64 = 32 << 20;
const MAX_ITEMS: usize = 10000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Download {
    pub id: String,
    pub seed: SearchResult,
    pub number: String,
    pub volume: Option<String>,
    pub bytes: u64,
    pub team: crate::reader::Preference,
}
impl Download {
    pub fn path(&self, dir: &Path) -> Option<PathBuf> {
        let uid = uuid::Uuid::parse_str(&self.id).ok()?;
        Some(dir.join(format!("{uid}.cbz")))
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Downloads {
    pub limit_gib: u64,
    pub auto: u8,
    pub delete_read: bool,
    pub saved: Vec<Download>,
}
impl Default for Downloads {
    fn default() -> Self {
        Self {
            limit_gib: 2,
            auto: 0,
            delete_read: false,
            saved: vec![],
        }
    }
}
impl Downloads {
    pub fn used(&self) -> u64 {
        self.saved
            .iter()
            .fold(0u64, |n, d| n.saturating_add(d.bytes))
    }
}

pub struct Writer {
    inner: ZipWriter<NamedTempFile>,
    count: usize,
    budget: u64,
}
fn space() -> io::Error {
    io::Error::other("Лимит загрузок исчерпан")
}
impl Writer {
    pub fn new(dir: &Path, budget: u64) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let file = NamedTempFile::new_in(dir)?;
        Ok(Self {
            inner: ZipWriter::new(file),
            count: 0,
            budget,
        })
    }
    pub fn add(&mut self, bytes: &[u8], ext: &str) -> io::Result<()> {
        if bytes.is_empty()
            || bytes.len() as u64 > MAX_PAGE
            || self.count >= MAX_ITEMS
            || !image_name(&format!("page.{ext}"))
            || !ext.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.count += 1;
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        self.inner
            .start_file(format!("{:05}.{ext}", self.count), options)?;
        self.inner.write_all(bytes)?;
        if self
            .inner
            .get_ref()
            .ok_or(io::ErrorKind::InvalidData)?
            .as_file()
            .metadata()?
            .len()
            > self.budget
        {
            return Err(space());
        }
        Ok(())
    }
    pub fn finish(self, path: &Path) -> io::Result<u64> {
        if self.count == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut tmp = self.inner.finish()?;
        let bytes = tmp.stream_position()?;
        if bytes > self.budget {
            return Err(space());
        }
        tmp.as_file().sync_data()?;
        tmp.persist_noclobber(path)?;
        Ok(bytes)
    }
}
fn image_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "gif"
        )
    })
}
enum Format {
    Folder,
    Zip,
    Rar,
}
pub struct Archive {
    path: PathBuf,
    names: Vec<String>,
    format: Format,
}
fn limited(r: impl Read, max: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    r.take(max + 1).read_to_end(&mut data)?;
    if data.len() as u64 > max {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(data)
}
#[cfg(windows)]
fn rar(path: &Path, name: Option<&str>) -> io::Result<Vec<u8>> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let exe = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or(io::ErrorKind::NotFound)?
        .join("System32/tar.exe");
    let mut cmd = Command::new(exe);
    cmd.creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .arg(if name.is_some() { "-xOf" } else { "-tf" })
        .arg(path);
    if let Some(n) = name {
        cmd.arg("--").arg(n);
    }
    let mut child = cmd.spawn()?;
    let data = limited(
        child.stdout.take().unwrap(),
        if name.is_some() { MAX_PAGE } else { 4 << 20 },
    );
    if data.is_err() {
        let _ = child.kill();
    }
    if !child.wait()?.success() {
        return Err(io::Error::other("Этот CBR не поддерживается системным tar"));
    }
    data
}
#[cfg(not(windows))]
fn rar(_: &Path, _: Option<&str>) -> io::Result<Vec<u8>> {
    Err(io::ErrorKind::Unsupported.into())
}

fn natural(name: &str) -> String {
    let mut key = String::new();
    let mut num = String::new();
    for c in name.to_lowercase().chars().chain(std::iter::once('\0')) {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        if !num.is_empty() {
            key.push_str(&format!("{num:0>20}"));
            num.clear()
        }
        key.push(c)
    }
    key
}
impl Archive {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let mut names = vec![];
        let format = if path.is_dir() {
            for entry in path.read_dir()?.take(MAX_ITEMS + 1) {
                let entry = entry?;
                if entry.file_type()?.is_file()
                    && let Ok(n) = entry.file_name().into_string()
                {
                    names.push(n);
                }
            }
            Format::Folder
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cbr") || e.eq_ignore_ascii_case("rar"))
        {
            names = String::from_utf8_lossy(&rar(&path, None)?)
                .lines()
                .map(String::from)
                .collect();
            Format::Rar
        } else {
            let zip = ZipArchive::new(File::open(&path)?)?;
            if zip.len() > MAX_ITEMS {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            names = zip
                .file_names()
                .filter_map(Result::ok)
                .map(String::from)
                .collect();
            Format::Zip
        };
        if names.len() > MAX_ITEMS {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        names.retain(|n| {
            n.len() < 1024
                && image_name(n)
                && !n.starts_with("__MACOSX/")
                && !n
                    .split(['/', '\\'])
                    .any(|p| p == ".." || p.starts_with("._"))
        });
        if names.is_empty() {
            return Err(io::Error::other("В архиве нет страниц"));
        }
        names.sort_by_cached_key(|n| natural(n));
        Ok(Self {
            path,
            names,
            format,
        })
    }
    pub fn count(&self) -> usize {
        self.names.len()
    }
    pub fn read(&self, i: usize) -> io::Result<Vec<u8>> {
        let name = self.names.get(i).ok_or(io::ErrorKind::InvalidInput)?;
        match self.format {
            Format::Zip => {
                let mut zip = ZipArchive::new(File::open(&self.path)?)?;
                limited(zip.by_name(name)?, MAX_PAGE)
            }
            Format::Folder => limited(File::open(self.path.join(name))?, MAX_PAGE),
            Format::Rar => rar(&self.path, Some(name)),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_preserves_original_and_enforces_budget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.cbz");
        let mut zip = Writer::new(dir.path(), 1024).unwrap();
        zip.add(b"first", "png").unwrap();
        zip.add(b"second", "jpg").unwrap();
        zip.finish(&path).unwrap();
        let pages = Archive::open(path.clone()).unwrap();
        assert_eq!(pages.read(1).unwrap(), b"second");
        assert_eq!(pages.read(0).unwrap(), b"first");
        assert!(pages.read(2).is_err());
        let mut full = Writer::new(dir.path(), 2).unwrap();
        let uncommitted = dir.path().join("excess.cbz");
        assert!(
            full.add(b"x", "jpg")
                .and_then(|_| full.finish(&uncommitted))
                .is_err()
        );
        assert!(!uncommitted.exists());
        assert!(natural("2.jpg") < natural("10.jpg"));
    }
}
