use super::*;
mod pairing;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};
pub const SITES: [&str; 6] = [
    "mangalib",
    "slashlib",
    "remanga",
    "mangabuff",
    "readmanga",
    "com-x.life",
];
pub struct Connection {
    pub pairing: pairing::Pairing,
    pub routes: BTreeMap<String, String>,
    pub selected: usize,
    pub proxy: Entity<InputState>,
    pub path: PathBuf,
    pub health: HashMap<SourceId, String>,
    pub monitor: Option<Job>,
    pub transfer: Option<Job>,
    pub message: String,
    pub low_memory: bool,
}
pub fn low_memory() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        GlobalMemoryStatusEx(&mut m) != 0
            && (m.ullAvailPhys < 2 << 30 || m.ullTotalPhys < 8 << 30 || m.dwMemoryLoad >= 85)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
impl Connection {
    pub fn new(base: PathBuf, window: &mut Window, cx: &mut Cx) -> Self {
        let routes = std::fs::read(base.join("proxies.json"))
            .ok()
            .and_then(|data| serde_json::from_slice::<BTreeMap<String, String>>(&data).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(k, v)| Some((k, sources::network::proxy_url(&v)?)))
            .collect::<BTreeMap<_, _>>();
        let proxy = cx.new(|cx| InputState::new(window, cx).placeholder("http://127.0.0.1:8080"));
        if let Some(value) = routes.get(SITES[0]) {
            proxy.update(cx, |s, cx| s.set_value(value.clone(), window, cx))
        }
        Self {
            pairing: pairing::Pairing::new(base.join("links")),
            path: base,
            routes,
            proxy,
            selected: 0,
            health: Default::default(),
            monitor: None,
            transfer: None,
            message: String::new(),
            low_memory: low_memory(),
        }
    }
    pub fn clients(&self) -> Result<(Arc<SourceRegistry>, Arc<ImageEngine>), String> {
        let reg = sources::registry_with(&self.routes).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let reg = {
            let mut reg = reg;
            reg.register(
                crate::session::com_source(
                    self.path.join("Profiles/com-x.life"),
                    self.routes.get("com-x.life").cloned(),
                )
                .map_err(|e| e.to_string())?,
            );
            reg
        };
        let routes = reg
            .iter()
            .filter_map(|s| {
                Some((
                    s.referer().to_owned(),
                    self.routes.get(s.id().as_str())?.clone(),
                ))
            })
            .collect();
        let engine = ImageEngine::with_routes(
            Some(self.path.join("cache")),
            routes,
            if self.low_memory { 12 } else { 32 },
        )
        .map_err(|e| e.to_string())?;
        Ok((Arc::new(reg), Arc::new(engine)))
    }
}
impl Shell {
    pub fn save_proxy(&mut self, cx: &mut Cx) {
        let c = &mut self.connection;
        let mut routes = c.routes.clone();
        let site = SITES[c.selected];
        let raw = c.proxy.read(cx).value();
        if raw.trim().is_empty() {
            routes.remove(site);
        } else if let Some(url) = sources::network::proxy_url(&raw) {
            routes.insert(site.into(), url);
        } else {
            self.account_status = Some(
                tr!(
                    "Enter an HTTP(S) URL without a username or password",
                    "Укажите HTTP(S)-адрес без логина и пароля"
                )
                .into(),
            );
            cx.notify();
            return;
        }
        std::mem::swap(&mut routes, &mut c.routes);
        let result = c.clients().and_then(|clients| {
            let mut tmp = tempfile::NamedTempFile::new_in(&c.path).map_err(|e| e.to_string())?;
            serde_json::to_writer(tmp.as_file_mut(), &c.routes).map_err(|e| e.to_string())?;
            tmp.persist(c.path.join("proxies.json"))
                .map_err(|e| e.to_string())?;
            Ok(clients)
        });
        self.account_status = Some(if let Ok((registry, images)) = result {
            self.registry = registry;
            self.images = images;
            c.health.remove(&SourceId::new(site));
            format_ui!(
                "{site} · saved for new requests",
                "{site} · сохранено для новых запросов"
            )
        } else {
            c.routes = routes;
            tr!(
                "Couldn’t save network settings",
                "Не удалось сохранить настройки сети"
            )
            .into()
        });
        cx.notify()
    }

    pub fn export_data(&mut self, cx: &mut Cx) {
        let data = self.library.portable();
        let path = self
            .connection
            .path
            .join(format!("RustyManga-{}.json", uuid::Uuid::new_v4()));
        self.connection.transfer =
            Some(
                self.run(
                    cx,
                    async move {
                        tokio::task::spawn_blocking(move || data.save(&path).map(|_| path)).await
                    },
                    |s, result, cx| {
                        s.connection.message = if let Ok(Ok(path)) = result {
                            cx.reveal_path(&path);
                            tr!("Export complete", "Экспорт готов").into()
                        } else {
                            tr!("Couldn’t create a backup", "Не удалось создать копию").into()
                        }
                    },
                ),
            );
    }
    pub fn import_data(&mut self, cx: &mut Cx) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Import from RustyManga JSON", "Добавить из JSON RustyManga").into()),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = picker.await
                && let Some(path) = paths.pop()
            {
                let _ = weak.update(cx, |s, cx| {
                    s.connection.transfer = Some(s.run(
                        cx,
                        async move {
                            tokio::task::spawn_blocking(move || {
                                if !path.is_file() || path.metadata()?.len() > 32 << 20 {
                                    return Err(std::io::ErrorKind::InvalidData.into());
                                }
                                Library::read(&path)
                            })
                            .await
                        },
                        |s, result, cx| {
                            s.connection.message = if let Ok(Ok(copy)) = result {
                                let added = s.library.merge_portable(copy);
                                s.persist(cx);
                                format_ui!(
                                    "Books added · {added}. Existing progress kept.",
                                    "Новых книг · {added}. Существующий прогресс сохранён."
                                )
                            } else {
                                tr!(
                                    "Select a RustyManga JSON file up to 32 MB",
                                    "Нужен JSON RustyManga до 32 МБ"
                                )
                                .into()
                            };
                        },
                    ))
                });
            }
        })
        .detach()
    }
    pub fn probe_sites(&mut self, cx: &mut Cx) {
        if self.connection.monitor.is_some() {
            return;
        }
        let sources = self.registry.clone();
        self.connection.health.clear();
        self.connection.monitor = Some(self.run(
            cx,
            async move {
                let mut report = HashMap::new();
                for site in sources.iter() {
                    let result =
                        tokio::time::timeout(Duration::from_secs(12), site.search("Наруто", 1))
                            .await;
                    let status = match result {
                        Ok(Ok(page)) if !page.results.is_empty() => {
                            tr!("Catalog available", "Каталог работает")
                        }
                        Ok(Ok(_)) => tr!("No results", "Пустая выдача"),
                        Ok(Err(_)) => tr!(
                            "Couldn’t load or read the response",
                            "Ошибка запроса или разбора"
                        ),
                        Err(_) => tr!("Timed out", "Таймаут"),
                    };
                    report.insert(site.id(), status.into());
                    tokio::time::sleep(Duration::from_millis(700)).await;
                }
                report
            },
            |s, report, _| {
                s.connection.health = report;
                s.connection.monitor = None
            },
        ));
        cx.notify()
    }
}
