use super::{LIMIT, Version, newer, verify};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const SETTING: &str = "automatic-updates";
const PACKAGE: &str = "pending-update";
const HEADER_LIMIT: u64 = 8192;

pub fn enabled(base: &Path) -> bool {
    base.join(SETTING).is_file()
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn set_enabled(base: &Path, on: bool) -> io::Result<()> {
    if on {
        fs::create_dir_all(base)?;
        fs::File::create(base.join(SETTING))?;
    } else {
        remove(&base.join(PACKAGE))?;
        remove(&base.join(SETTING))?;
    }
    Ok(())
}

// Keep only signed data across sessions. Never execute a helper saved by a previous run.
pub(super) fn write(
    base: &Path,
    version: &Version,
    signature: &[u8],
    data: &[u8],
) -> io::Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(base)?;
    serde_json::to_writer(&mut file, &(version.to_string(), signature))?;
    file.write_all(b"\n")?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    Ok(file)
}

pub fn commit(base: &Path, file: NamedTempFile) -> io::Result<()> {
    file.persist(base.join(PACKAGE))?;
    Ok(())
}

pub fn available(base: &Path) -> bool {
    enabled(base) && base.join(PACKAGE).is_file()
}

fn read(file: impl Read, key: &[u8]) -> Result<(Version, Vec<u8>, Vec<u8>), String> {
    let invalid = || tr!("Invalid update file", "Файл обновления повреждён").to_owned();
    let mut reader = BufReader::new(file);
    let mut header = Vec::new();
    reader
        .by_ref()
        .take(HEADER_LIMIT)
        .read_until(b'\n', &mut header)
        .map_err(|_| invalid())?;
    if header.last() != Some(&b'\n') {
        return Err(invalid());
    }
    let (version, sig): (String, Vec<u8>) =
        serde_json::from_slice(&header).map_err(|_| invalid())?;
    let version = newer(&format!("v{version}"))?.ok_or_else(invalid)?;
    let mut bytes = Vec::new();
    reader
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    if bytes.is_empty() || bytes.len() > LIMIT || sig.len() > 1024 {
        return Err(invalid());
    }
    verify(&version, key, &bytes, &sig)?;
    Ok((version, sig, bytes))
}

#[cfg(windows)]
pub fn launch(base: &Path) -> Result<(), String> {
    let install = super::directory()?;
    let path = base.join(PACKAGE);
    let mut key = Vec::new();
    fs::File::open(install.join("update-key.der"))
        .and_then(|f| f.take(4097).read_to_end(&mut key))
        .map_err(|e| e.to_string())?;
    let file = fs::File::open(&path).map_err(|e| e.to_string())?;
    // Consume once, including invalid or superseded versions. A rollback must not loop.
    let package = read(file, &key);
    remove(&path).map_err(|e| e.to_string())?;
    let (version, sig, bytes) = package?;
    let apply = super::windows::stage(install, version, &bytes, &sig).map_err(|e| e.to_string())?;
    apply()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_update_is_local_opt_in_and_disabling_discards_pending() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        assert!(!enabled(base));
        set_enabled(base, true).unwrap();
        assert!(enabled(base));
        let file = write(base, &Version::new(999, 0, 0), b"sig", b"exe").unwrap();
        assert!(!available(base));
        commit(base, file).unwrap();
        assert!(available(base));
        set_enabled(base, false).unwrap();
        assert!(!enabled(base));
        set_enabled(base, true).unwrap();
        assert!(!available(base));
    }

    #[test]
    fn never_install_corrupt_unsigned_or_superseded_packages() {
        let dir = tempfile::tempdir().unwrap();
        for v in [
            Version::new(999, 0, 0),
            Version::parse(super::super::CURRENT).unwrap(),
        ] {
            let file = write(dir.path(), &v, b"bad", b"exe").unwrap();
            assert!(read(file.reopen().unwrap(), super::super::KEY).is_err());
        }
        assert!(read(&vec![0; HEADER_LIMIT as usize + 1][..], super::super::KEY).is_err());
    }
}
