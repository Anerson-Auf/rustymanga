use bytes::Bytes;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    time::Duration,
};

pub(crate) struct Disk {
    dir: PathBuf,
    limit: u64,
}
impl Disk {
    pub fn new(dir: PathBuf, limit: u64) -> Self {
        Self { dir, limit }
    }
    fn path(&self, url: &str, referer: &str) -> PathBuf {
        let mut hash = Sha256::new();
        hash.update(url);
        hash.update([0]);
        hash.update(referer);
        use std::fmt::Write;
        let mut name = String::new();
        for byte in hash.finalize() {
            let _ = write!(name, "{byte:02x}");
        }
        self.dir.join(name).with_extension("page")
    }
    pub fn read(&self, url: &str, referer: &str) -> Option<Bytes> {
        let path = self.path(url, referer);
        let m = fs::metadata(&path).ok()?;
        if m.len() > 20 << 20 || m.modified().ok()?.elapsed().ok()? > Duration::from_secs(7 * 86400)
        {
            return None;
        }
        fs::read(path).ok().map(Bytes::from)
    }
    pub fn remove(&self, url: &str, referer: &str) {
        let _ = fs::remove_file(self.path(url, referer));
    }
    pub fn write(&self, url: &str, referer: &str, body: &[u8]) -> io::Result<()> {
        if body.len() as u64 > self.limit {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        tmp.write_all(body)?;
        tmp.persist(self.path(url, referer))?;
        let mut size = 0;
        let mut files = vec![];
        for entry in fs::read_dir(&self.dir)?.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "page")
                && let Ok(m) = entry.metadata()
            {
                size += m.len();
                files.push((m.modified().ok(), m.len(), p));
            }
        }
        if size > self.limit {
            files.sort_unstable();
            for (_, len, path) in files {
                if size <= self.limit {
                    break;
                }
                if fs::remove_file(path).is_ok() {
                    size -= len
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_and_partitioned() {
        let tmp = tempfile::tempdir().unwrap();
        let d = Disk::new(tmp.path().into(), 8);
        d.write("a", "r", b"12345").unwrap();
        assert!(d.read("a", "other").is_none());
        assert!(d.read("a", "r").is_some());
        d.write("b", "r", b"12345").unwrap();
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}
