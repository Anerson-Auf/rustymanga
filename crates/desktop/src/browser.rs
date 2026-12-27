use super::{Cx, Reading, ScrollStrategy, Shell};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, ServerOptions},
    sync::{mpsc, oneshot},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{Pipes::*, Threading::*},
};

const PIPE: &str = r"\\.\pipe\org.rustymanga.reader.v1";
const MAX: usize = 2 * 1024 * 1024;
const ORIGIN: &str = "chrome-extension://gebhghcgceiebcmadddaecdghminhnhb/";
type Delivery = (Vec<u8>, oneshot::Sender<u8>);

fn same_exe(handle: &impl AsRawHandle, on_server: bool) -> bool {
    unsafe {
        let mut pid = 0;
        let get_pid = if on_server {
            GetNamedPipeClientProcessId
        } else {
            GetNamedPipeServerProcessId
        };
        if get_pid(handle.as_raw_handle(), &mut pid) == 0 {
            return false;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        ok != 0
            && std::env::current_exe().is_ok_and(|exe| {
                exe.as_os_str() == std::ffi::OsString::from_wide(&path[..len as usize])
            })
    }
}

fn read_message(mut reader: impl Read) -> io::Result<Vec<u8>> {
    let mut size = [0; 4];
    reader.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if !(1..=MAX).contains(&len) {
        return Err(io::Error::other("size"));
    }
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}
async fn relay(bytes: &[u8]) -> io::Result<u8> {
    let mut pipe = ClientOptions::new().open(PIPE)?;
    if !same_exe(&pipe, false) {
        return Err(io::Error::other("receiver"));
    }
    pipe.write_u32_le(bytes.len() as u32).await?;
    pipe.write_all(bytes).await?;
    pipe.read_u8().await
}

pub fn native_host() -> bool {
    let Some(origin) = std::env::args()
        .nth(1)
        .filter(|s| s.starts_with("chrome-extension://"))
    else {
        return false;
    };
    if origin != ORIGIN {
        return true;
    }
    let result = read_message(io::stdin().lock()).and_then(|bytes| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(8), relay(&bytes)).await? })
    });
    let message = match result {
        Ok(1) => tr!(
            "Chapter opened in RustyManga.",
            "Глава открыта в RustyManga."
        ),
        Ok(2) => tr!(
            "Open this title in RustyManga, wait for the chapters to load and check the translation.",
            "Откройте этот тайтл в RustyManga и дождитесь списка глав. Проверьте перевод."
        ),
        Ok(_) => tr!(
            "Check the chapter and image URLs. This format isn’t supported yet.",
            "Проверьте главу и адреса изображений. Этот формат пока не поддерживается."
        ),
        Err(_) => tr!(
            "Start the installed RustyManga app and try sending again.",
            "Запустите установленную RustyManga и повторите отправку."
        ),
    };
    let reply = json!({"ok":matches!(result,Ok(1)),"message":message}).to_string();
    let mut out = io::stdout().lock();
    let _ = out
        .write_all(&(reply.len() as u32).to_le_bytes())
        .and_then(|_| out.write_all(reply.as_bytes()))
        .and_then(|_| out.flush());
    true
}

async fn listen(sender: mpsc::Sender<Delivery>) -> io::Result<()> {
    let mut pipe = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(PIPE)?;
    loop {
        tokio::select! {
            _ = sender.closed()=>return Ok(()),
            result = pipe.connect()=> result?,
        }
        let connection = &mut pipe;
        let _ = tokio::time::timeout(Duration::from_secs(6), async {
            if !same_exe(connection, true) {
                return Ok(());
            }
            let len = connection.read_u32_le().await? as usize;
            if !(1..=MAX).contains(&len) {
                return Ok(());
            }
            let mut bytes = vec![0; len];
            connection.read_exact(&mut bytes).await?;
            let (reply, rx) = oneshot::channel();
            if sender.send((bytes, reply)).await.is_err() {
                return Ok(());
            }
            connection.write_u8(rx.await.unwrap_or(0)).await?;
            // Wait for the peer to read the reply before DisconnectNamedPipe.
            let _ = connection.read_u8().await;
            Ok::<(), io::Error>(())
        })
        .await;
        pipe.disconnect()?;
    }
}

impl Shell {
    pub fn listen_for_browser(&self, cx: &mut Cx) {
        let (sender, mut rx) = mpsc::channel(1);
        self.runtime.spawn(listen(sender));
        cx.spawn(async move |view, cx| {
            while let Some((bytes, reply)) = rx.recv().await {
                if reply.is_closed() {
                    continue;
                }
                let status = view
                    .update(cx, |s, cx| s.receive_chapter(&bytes, cx))
                    .unwrap_or_default();
                let _ = reply.send(status);
            }
        })
        .detach();
    }

    fn receive_chapter(&mut self, bytes: &[u8], cx: &mut Cx) -> u8 {
        let Ok(payload) = serde_json::from_slice::<Value>(bytes) else {
            return 0;
        };
        let Some(url) = payload["chapter"]
            .as_str()
            .filter(|s| s.len() <= 4096)
            .and_then(|s| url::Url::parse(s).ok())
        else {
            return 0;
        };
        let Some(links) = payload["pages"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 1500)
            .and_then(|a| {
                a.iter()
                    .map(|s| s.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
            })
        else {
            return 0;
        };
        let mut tabs = self.tabs.iter().collect::<Vec<_>>();
        tabs.sort_by_key(|t| Some(t.id) != self.active);
        for tab in tabs {
            let Some(book) = &tab.book else {
                continue;
            };
            for (row, entry) in book.chapters.iter().enumerate() {
                for (col, version) in entry.editions.iter().enumerate() {
                    let Some(chapter) = sources::AccountChapter::new(version.clone()) else {
                        continue;
                    };
                    if !chapter.browser_match(&url) {
                        continue;
                    }
                    let Some(pages) = chapter.browser_pages(&links) else {
                        return 0;
                    };
                    let Some(provider) = self.registry.get(&version.chapter.manga_id.source) else {
                        return 0;
                    };
                    let id = tab.id;
                    let pref = version.identity();
                    let t = self.tab_mut(id).unwrap();
                    t.load = None;
                    t.rev += 1;
                    t.busy = false;
                    t.error = None;
                    t.denied = None;
                    t.jump = None;
                    t.reading = Some(Reading {
                        edition: col,
                        pages,
                        referer: provider.referer(),
                    });
                    t.chapter = row;
                    t.preferred = Some(pref);
                    t.private = true;
                    t.page = 0;
                    t.y = 0.;
                    t.x = 0.;
                    t.scroll
                        .scroll_to_item(t.row_position(row), ScrollStrategy::Center);
                    self.activate(id, cx);
                    return 1;
                }
            }
        }
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_native_messages() {
        assert_eq!(read_message(&b"\x02\0\0\0{}"[..]).unwrap(), b"{}");
        assert!(read_message(&b"\x04\0\0\0{}"[..]).is_err());
        assert!(read_message(&[255u8; 4][..]).is_err());
        assert!(read_message(&[0u8; 4][..]).is_err());
    }
    #[test]
    fn host_origin_matches_extension() {
        let host: Value =
            serde_json::from_str(include_str!("../../../packaging/windows/browser-host.json"))
                .unwrap();
        assert_eq!(host["allowed_origins"], json!([ORIGIN]));
    }
}
