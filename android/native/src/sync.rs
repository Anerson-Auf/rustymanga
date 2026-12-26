use super::*;
use library_bridge::{Endpoint, Link, Mode, Snapshot};

fn mode(server: bool) -> Mode {
    if server { Mode::Account } else { Mode::Direct }
}

#[derive(uniffi::Record)]
pub struct SyncResult {
    pub paired: bool,
    pub account: bool,
    pub direct_ok: bool,
    pub server_ok: bool,
}

#[uniffi::export]
impl Mobile {
    pub fn connected(&self, server: bool) -> bool {
        Link::path(&self.root, mode(server)).is_file()
    }
    pub fn disconnect(&self, server: bool) -> Result<(), Failure> {
        let _sync = self.sync_lock.lock().map_err(|_| Failure::Storage)?;
        Link::remove(&self.root, mode(server)).map_err(|_| Failure::Storage)
    }
    pub fn link_address(&self, code: String, server: bool) -> Result<String, Failure> {
        let endpoint = Endpoint::parse(&code).map_err(|_| Failure::Unavailable)?;
        if endpoint.mode != mode(server) {
            return Err(Failure::Unavailable);
        }
        Ok(endpoint.address.to_string())
    }
    pub fn synchronize(&self, code: Option<String>, server: bool) -> Result<SyncResult, Failure> {
        let _sync = self
            .sync_lock
            .try_lock()
            .map_err(|_| Failure::Unavailable)?;
        if let Some(raw) = code {
            self.link_address(raw.clone(), server)?;
            let endpoint = Endpoint::parse(&raw).map_err(|_| Failure::Unavailable)?;
            Link::save(&self.root, endpoint).map_err(|_| Failure::Storage)?;
        }
        let mut result = SyncResult {
            paired: self.connected(false),
            account: self.connected(true),
            direct_ok: false,
            server_ok: false,
        };
        let initial = Snapshot::from_library(&self.library.lock().map_err(|_| Failure::Storage)?.1);
        let mut local = initial.clone();
        let mut pending = Vec::new();
        for server in [false, true] {
            let Ok(link) = Link::load(&self.root, mode(server)) else {
                continue;
            };
            if let Ok(merged) = link.sync(&local) {
                if server {
                    result.server_ok = true;
                } else {
                    result.direct_ok = true;
                }
                local = merged.clone();
                pending.push((link, merged));
            }
        }
        if !pending.is_empty() {
            self.change(|lib| {
                local.merge(&Snapshot::from_library(lib), &initial, false);
                local.apply(lib);
            })?;
            for (link, merged) in pending {
                link.acknowledge(&merged).map_err(|_| Failure::Storage)?;
            }
        }
        Ok(result)
    }
}
