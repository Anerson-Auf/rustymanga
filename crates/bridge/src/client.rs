use super::*;
use std::io::Write;
use std::path::PathBuf;

#[cfg(windows)]
#[path = "lan.rs"]
mod lan;

#[cfg(windows)]
pub fn host_ip() -> io::Result<std::net::Ipv4Addr> {
    lan::physical_ipv4()
}

#[cfg(not(windows))]
pub fn host_ip() -> io::Result<std::net::Ipv4Addr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0")?;
    socket.connect("192.0.2.1:9")?;
    match socket.local_addr()?.ip() {
        std::net::IpAddr::V4(ip) if ip.is_private() => Ok(ip),
        _ => Err(ErrorKind::AddrNotAvailable.into()),
    }
}

pub struct Link {
    dir: PathBuf,
    pub endpoint: Endpoint,
}
impl Link {
    pub fn path(dir: &Path, mode: Mode) -> PathBuf {
        dir.join(match mode {
            Mode::Direct => "paired.rmkey",
            Mode::Account => "account.rmkey",
        })
    }
    fn base(dir: &Path, mode: Mode) -> PathBuf {
        Self::path(dir, mode).with_extension("rmbase")
    }
    pub fn save(dir: &Path, endpoint: Endpoint) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(endpoint.encode().as_bytes())?;
        file.as_file().sync_all()?;
        let path = Self::path(dir, endpoint.mode);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(&endpoint.encode()) {
            Self::remove(dir, endpoint.mode)?;
        }
        file.persist(path)?;
        Ok(Self {
            dir: dir.into(),
            endpoint,
        })
    }
    pub fn load(dir: &Path, mode: Mode) -> io::Result<Self> {
        let endpoint = Endpoint::parse(&std::fs::read_to_string(Self::path(dir, mode))?)?;
        if endpoint.mode != mode {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(Self {
            dir: dir.into(),
            endpoint,
        })
    }
    pub fn remove(dir: &Path, mode: Mode) -> io::Result<()> {
        for path in [Self::path(dir, mode), Self::base(dir, mode)] {
            if path.try_exists()? {
                std::fs::remove_file(path)?;
            }
        }
        Ok(())
    }
    pub fn sync(&self, current: &Snapshot) -> io::Result<Snapshot> {
        let path = Self::base(&self.dir, self.endpoint.mode);
        let base = Snapshot::load(&path)?;
        exchange(&self.endpoint, current, &base)
    }
    pub fn acknowledge(&self, result: &Snapshot) -> io::Result<()> {
        let current = Self::load(&self.dir, self.endpoint.mode)?;
        if current.endpoint.encode() != self.endpoint.encode() {
            return Err(ErrorKind::NotConnected.into());
        }
        result.store(&Self::base(&self.dir, self.endpoint.mode))
    }
}
