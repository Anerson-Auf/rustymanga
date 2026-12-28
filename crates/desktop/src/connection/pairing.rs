use super::*;
use library_bridge::{Endpoint, Link, Mode, Snapshot, host_ip, receive};
use std::net::SocketAddrV4;
use tokio::net::TcpListener;

pub struct Pairing {
    dir: PathBuf,
    listener: Option<Arc<TcpListener>>,
    accept: Option<Job>,
    hide: Option<Job>,
    sync: Option<Job>,
    pending: Option<Job>,
    pub account: bool,
    pub status: String,
    pub code: Option<Arc<RenderImage>>,
}

impl Pairing {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            account: Link::path(&dir, Mode::Account).is_file(),
            dir,
            listener: None,
            accept: None,
            hide: None,
            sync: None,
            pending: None,
            code: None,
            status: String::new(),
        }
    }
    pub fn address(&self) -> Option<std::net::SocketAddr> {
        self.listener.as_ref()?.local_addr().ok()
    }
    pub fn busy(&self) -> bool {
        self.sync.is_some()
    }
}

fn qr(endpoint: &Endpoint) -> Option<Arc<RenderImage>> {
    let code = qrcode::QrCode::new(endpoint.encode()).ok()?;
    let width = code.width() + 8;
    let size = (width * 6) as u32;
    let image = image::RgbaImage::from_fn(size, size, |x, y| {
        let x = x as usize / 6;
        let y = y as usize / 6;
        let black = (4..width - 4).contains(&x)
            && (4..width - 4).contains(&y)
            && code[(x - 4, y - 4)] == qrcode::Color::Dark;
        if black {
            image::Rgba([0, 0, 0, 255])
        } else {
            image::Rgba([255; 4])
        }
    });
    Some(texture(image).image)
}

impl Shell {
    fn sharing_snapshot(&self) -> Snapshot {
        Snapshot::from_desktop(
            &self.library,
            self.capture_tabs().into_iter().map(|t| t.item).collect(),
        )
    }

    pub fn resume_links(&mut self, cx: &mut Cx) {
        let dir = &self.connection.pairing.dir;
        if self.save.is_some() && Link::path(dir, Mode::Direct).is_file() {
            self.open_pairing(false, cx);
        }
        if self.connection.pairing.account {
            self.account_sync(cx);
        }
    }

    pub fn hide_pairing(&mut self) {
        if let Some(image) = self.connection.pairing.code.take() {
            self.trash.push(image);
        }
        self.connection.pairing.hide = None;
    }

    pub fn show_pairing(&mut self, account: bool, cx: &mut Cx) {
        self.hide_pairing();
        let mode = if account { Mode::Account } else { Mode::Direct };
        if let Ok(link) = Link::load(&self.connection.pairing.dir, mode) {
            self.connection.pairing.code = qr(&link.endpoint);
            self.connection.pairing.hide = Some(self.run(
                cx,
                async { tokio::time::sleep(Duration::from_secs(120)).await },
                |s, _, _| s.hide_pairing(),
            ));
        }
        cx.notify();
    }

    pub fn open_pairing(&mut self, show: bool, cx: &mut Cx) {
        if self.save.is_none() {
            self.connection.pairing.status = tr!(
                "Restore access to your local library first",
                "Сначала восстановите доступ к локальной библиотеке"
            )
            .into();
            cx.notify();
            return;
        }
        let current = self.connection.pairing.address();
        let ip = host_ip();
        if let (Ok(ip), Some(addr)) = (&ip, current)
            && addr.ip() == *ip
        {
            if show {
                self.show_pairing(false, cx);
            }
            return;
        }
        self.hide_pairing();
        self.connection.pairing.accept = None;
        self.connection.pairing.listener = None;
        let dir = self.connection.pairing.dir.clone();
        let open = || -> std::io::Result<_> {
            let ip = ip?;
            let old = Link::load(&dir, Mode::Direct).ok();
            let addr = SocketAddrV4::new(ip, old.as_ref().map_or(0, |l| l.endpoint.address.port()));
            let server = match std::net::TcpListener::bind(addr) {
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && old.is_some() => {
                    std::net::TcpListener::bind((ip, 0))?
                }
                result => result?,
            };
            server.set_nonblocking(true)?;
            let address = SocketAddrV4::new(ip, server.local_addr()?.port());
            let old_address = old.as_ref().map(|link| link.endpoint.address);
            let mut endpoint = if let Some(saved) = old {
                saved.endpoint
            } else {
                Endpoint::new(address, Mode::Direct)?
            };
            endpoint.address = address;
            let _context = self.runtime.enter();
            let socket = TcpListener::from_std(server)?;
            let changed = old_address.is_some_and(|previous| previous != address);
            Link::save(&dir, endpoint)?;
            Ok((Arc::new(socket), changed))
        };
        match open() {
            Ok((listener, changed)) => {
                self.connection.pairing.listener = Some(listener);
                self.connection.pairing.status = if changed {
                    tr!(
                        "Your PC address changed. Scan the QR code again.",
                        "Адрес ПК изменился. Отсканируйте QR заново."
                    )
                    .into()
                } else {
                    tr!(
                        "Connect your phone and PC to the same router.",
                        "Подключите телефон к тому же роутеру, что и ПК."
                    )
                    .into()
                };
                self.listen_phone(cx);
                if show {
                    self.show_pairing(false, cx);
                }
            }
            Err(_) => {
                self.connection.pairing.status = tr!(
                    "No local address. Check Ethernet or Wi-Fi and try again.",
                    "Нет локального адреса. Проверьте Ethernet или Wi-Fi и повторите."
                )
                .into()
            }
        }
        cx.notify();
    }

    fn listen_phone(&mut self, cx: &mut Cx) {
        let Some(listener) = self.connection.pairing.listener.clone() else {
            return;
        };
        let dir = self.connection.pairing.dir.clone();
        self.connection.pairing.accept = Some(self.run(
            cx,
            async move {
                let (socket, _) = listener.accept().await.ok()?;
                tokio::task::spawn_blocking(move || {
                    let socket = socket.into_std().ok()?;
                    socket.set_nonblocking(false).ok()?;
                    Link::load(&dir, Mode::Direct)
                        .ok()?
                        .endpoint
                        .accept(socket)
                        .ok()
                })
                .await
                .ok()
                .flatten()
            },
            |s, channel, cx| {
                let Some(channel) = channel else {
                    s.listen_phone(cx);
                    return;
                };
                let current = s.sharing_snapshot();
                let initial = current.clone();
                s.connection.pairing.accept = Some(s.run(
                    cx,
                    async move {
                        tokio::task::spawn_blocking(move || {
                            receive(channel, current, false, |_| Ok(()))
                        })
                        .await
                    },
                    move |s, result, cx| {
                        if let Ok(Ok(mut merged)) = result {
                            merged.merge(&s.sharing_snapshot(), &initial, false);
                            s.apply_exchange(&merged, cx);
                            s.hide_pairing();
                            s.connection.pairing.status =
                                tr!("Synced with phone", "Синхронизировано с телефоном").into();
                            if s.connection.pairing.account {
                                s.account_sync(cx);
                            }
                        } else {
                            s.connection.pairing.status =
                                tr!("Connection interrupted", "Соединение прервано").into();
                        }
                        s.listen_phone(cx);
                    },
                ));
            },
        ));
    }

    pub fn forget_link(&mut self, account: bool, cx: &mut Cx) {
        self.hide_pairing();
        let p = &mut self.connection.pairing;
        if account {
            p.pending = None;
            p.sync = None;
            p.account = false;
        } else {
            p.accept = None;
            p.listener = None;
        }
        let mode = if account { Mode::Account } else { Mode::Direct };
        p.status = if Link::remove(&p.dir, mode).is_ok() {
            tr!("Disconnected", "Отключено").into()
        } else {
            tr!("Couldn’t delete the key", "Не удалось удалить ключ").into()
        };
        cx.notify();
    }

    pub fn choose_account(&mut self, cx: &mut Cx) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Choose account.rmkey", "Выберите account.rmkey").into()),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = selection.await
                && let Some(path) = paths.pop()
            {
                let endpoint = path
                    .metadata()
                    .ok()
                    .filter(|m| m.is_file() && m.len() <= 128)
                    .and_then(|_| std::fs::read_to_string(path).ok())
                    .and_then(|s| Endpoint::parse(&s).ok())
                    .filter(|e| e.mode == Mode::Account);
                let _ = weak.update(cx, |s, cx| {
                    let p = &mut s.connection.pairing;
                    if let Some(endpoint) = endpoint
                        && Link::save(&p.dir, endpoint).is_ok()
                    {
                        p.account = true;
                        s.account_sync(cx);
                    } else {
                        p.status = tr!(
                            "An account.rmkey access file is required",
                            "Нужен файл доступа account.rmkey"
                        )
                        .into();
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn queue_account_sync(&mut self, cx: &mut Cx) {
        if !self.connection.pairing.account || self.save.is_none() {
            return;
        }
        self.connection.pairing.pending = Some(self.run(
            cx,
            async { tokio::time::sleep(Duration::from_secs(5)).await },
            |s, _, cx| s.account_sync(cx),
        ));
    }

    fn apply_exchange(&mut self, result: &Snapshot, cx: &mut Cx) {
        result.apply(&mut self.library);
        if self.section == Section::Interests
            && self.books.interests.profile != self.library.interests()
        {
            self.request_interests(cx);
        }
        self.persist(cx);
        if self.active.is_none() {
            self.regroup();
            self.rebuild_list();
            if matches!(
                self.section,
                Section::Library
                    | Section::Interests
                    | Section::Calendar
                    | Section::Dismissed
                    | Section::History
                    | Section::Favorites
                    | Section::Pins
                    | Section::Picks
                    | Section::News
                    | Section::Catalog
            ) {
                self.refresh_covers(cx);
            }
        }
    }

    pub fn account_sync(&mut self, cx: &mut Cx) {
        if !self.connection.pairing.account || self.save.is_none() {
            return;
        }
        if self.connection.pairing.busy() {
            self.queue_account_sync(cx);
            return;
        }
        self.connection.pairing.pending = None;
        let dir = self.connection.pairing.dir.clone();
        let initial = self.sharing_snapshot();
        let local = initial.clone();
        self.connection.pairing.status =
            tr!("Connecting to server…", "Подключаемся к серверу…").into();
        self.connection.pairing.sync = Some(self.run(
            cx,
            async move {
                tokio::task::spawn_blocking(move || {
                    let link = Link::load(&dir, Mode::Account).ok()?;
                    let result = link.sync(&local).ok()?;
                    Some((link, result))
                })
                .await
            },
            move |s, result, cx| {
                s.connection.pairing.sync = None;
                if let Ok(Some((link, mut merged))) = result {
                    let acknowledged = link.acknowledge(&merged).is_ok();
                    merged.merge(&s.sharing_snapshot(), &initial, true);
                    s.apply_exchange(&merged, cx);
                    s.connection.pairing.status = if acknowledged {
                        tr!("Synced with server", "Синхронизировано с сервером").into()
                    } else {
                        tr!(
                            "Couldn’t save sync state",
                            "Не удалось сохранить состояние обмена"
                        )
                        .into()
                    };
                } else {
                    s.connection.pairing.status = tr!(
                        "Server unavailable. Changes saved on this device.",
                        "Сервер недоступен. Изменения сохранены на устройстве."
                    )
                    .into();
                }
            },
        ));
        cx.notify();
    }
}
