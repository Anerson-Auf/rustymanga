use domain::ChapterPage;
use sources::AccountChapter;
use std::path::PathBuf;
use tokio::sync::oneshot;

#[cfg(windows)]
fn catalog_path(url: &url::Url) -> bool {
    if url.origin().ascii_serialization() != "https://com-x.life"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let path = url.path().trim_matches('/');
    let parts: Vec<_> = path.split('/').collect();
    match parts.as_slice() {
        ["search", query] => !query.is_empty(),
        ["search", query, "page", n] => !query.is_empty() && n.parse::<u32>().is_ok_and(|n| n > 0),
        [slug] => {
            slug.ends_with(".html")
                && slug
                    .split_once('-')
                    .is_some_and(|(id, _)| id.parse::<u64>().is_ok())
        }
        _ => false,
    }
}

#[cfg(windows)]
pub fn com_source(
    profile: PathBuf,
    proxy: Option<String>,
) -> application::ports::SourceResult<sources::WebSource> {
    use std::sync::Arc;
    let slot = Arc::new(tokio::sync::Semaphore::new(1));
    let route = proxy.clone();
    sources::WebSource::com_with_profile(proxy.as_deref(), move |url| {
        let (profile, proxy, slot) = (profile.clone(), route.clone(), slot.clone());
        async move {
            if !profile.is_dir() || !catalog_path(&url) {
                return Err(tr!(
                    "Use “Sign in” to open Com-X",
                    "Откройте Com-X через «Войти»"
                )
                .into());
            }
            let _permit = slot.acquire().await?;
            match open(profile, url.into(), None, Mode::Catalog, proxy).await? {
                Outcome::Catalog(body) => Ok(body),
                _ => Err(tr!(
                    "Couldn’t open the Com-X catalog",
                    "Каталог Com-X не открылся"
                )
                .into()),
            }
        }
    })
}

pub enum Outcome {
    #[cfg(windows)]
    Catalog(String),
    Pages(Vec<ChapterPage>),
    NotFound(i32),
    Closed,
    Unconfirmed,
    Confirmed,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Check,
    #[cfg(windows)]
    Catalog,
    Interactive,
}

pub async fn open(
    profile: PathBuf,
    url: String,
    chapter: Option<AccountChapter>,
    mode: Mode,
    proxy: Option<String>,
) -> Result<Outcome, String> {
    let (tx, rx) = oneshot::channel();
    #[cfg(windows)]
    std::thread::Builder::new()
        .name("reader-session".into())
        .spawn(move || {
            let result = win::show(profile, url, chapter, mode, proxy, &tx).map_err(|_| {
                tr!(
                    "Couldn’t open WebView2. Check your Edge WebView2 installation.",
                    "Не удалось открыть WebView2. Проверьте установку Edge WebView2."
                )
                .to_owned()
            });
            let _ = tx.send(result);
        })
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    {
        let _ = (profile, url, chapter, mode, proxy);
        let _ = tx.send(Err(tr!(
            "In-app sign-in is available on Windows",
            "Встроенный вход доступен в Windows"
        )
        .to_string()));
    }
    if mode != Mode::Interactive {
        return tokio::time::timeout(std::time::Duration::from_secs(12), rx)
            .await
            .map_err(|_| {
                tr!(
                    "The website took too long to respond. Try again.",
                    "Сайт не ответил вовремя. Повторите попытку."
                )
                .to_owned()
            })?
            .map_err(|_| tr!("Sign-in window closed", "Окно входа закрыто").to_owned())?;
    }
    rx.await
        .map_err(|_| tr!("Sign-in window closed", "Окно входа закрыто").to_owned())?
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
            System::{Com::*, LibraryLoader::GetModuleHandleW},
            UI::WindowsAndMessaging::*,
        },
        core::{HSTRING, Interface, PCWSTR, PWSTR, w},
    };
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    type Reply = oneshot::Sender<std::result::Result<Outcome, String>>;
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_DESTROY {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
    struct Host(HWND);
    impl Drop for Host {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
                CoUninitialize();
            }
        }
    }
    fn content(stream: IStream) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut n = 0;
            unsafe { stream.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n)) }
                .ok()
                .ok()?;
            if n == 0 {
                break;
            }
            if bytes.len() + n as usize > 8 * 1024 * 1024 {
                return None;
            }
            bytes.extend_from_slice(&buf[..n as usize]);
        }
        Some(bytes)
    }
    pub(super) fn show(
        profile: PathBuf,
        url: String,
        chapter: Option<AccountChapter>,
        mode: Mode,
        proxy: Option<String>,
        reply: &Reply,
    ) -> Result<Outcome> {
        std::fs::create_dir_all(&profile)?;
        let folder = HSTRING::from(profile.as_os_str());
        // All COM objects and their callbacks live on this one STA thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let class = w!("RustyMangaSession");
            let instance = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: class,
                hInstance: instance.into(),
                ..Default::default()
            });
            let host = Host(CreateWindowExW(
                Default::default(),
                class,
                tr!(w!("RustyManga · Sign in"), w!("RustyManga · Вход на сайт")),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                960,
                760,
                None,
                None,
                Some(instance.into()),
                None,
            )?);
            let hwnd = host.0;
            crate::window_icon::set(hwnd);
            let (send, recv) = mpsc::channel();
            let options: ICoreWebView2EnvironmentOptions =
                CoreWebView2EnvironmentOptions::default().into();
            if let Some(url) = proxy.and_then(|p| sources::network::proxy_url(&p)) {
                options.SetAdditionalBrowserArguments(&HSTRING::from(format!(
                    "--proxy-server={url}"
                )))?;
            }
            CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
                Box::new(move |h| {
                    CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &h)
                        .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |status, env| {
                    status?;
                    let _ = send.send(env);
                    Ok(())
                }),
            )?;
            let env = recv.recv()?.ok_or("WebView2 runtime unavailable")?;
            if reply.is_closed() {
                return Ok(Outcome::Closed);
            }
            let (send, recv) = mpsc::channel();
            CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
                Box::new(move |h| {
                    env.CreateCoreWebView2Controller(hwnd, &h)
                        .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |status, c| {
                    status?;
                    let _ = send.send(c);
                    Ok(())
                }),
            )?;
            let controller = recv.recv()?.ok_or("WebView2 controller unavailable")?;
            if reply.is_closed() {
                controller.Close()?;
                return Ok(Outcome::Closed);
            }
            let web = controller.CoreWebView2()?;
            web.Settings()?.SetAreDevToolsEnabled(false)?;
            let mut token = 0;
            let catalog = Rc::new(RefCell::new(None));
            if mode == Mode::Catalog {
                let requested = url::Url::parse(&url)?;
                if !catalog_path(&requested) {
                    return Err("Invalid Com-X URL".into());
                }
                web.Settings()?.SetAreDefaultScriptDialogsEnabled(false)?;
                web.add_NewWindowRequested(
                    &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                        if let Some(args) = args {
                            args.SetHandled(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let output = catalog.clone();
                let script = include_str!("com_catalog.js").replace(
                    "__REQUEST_PATH__",
                    &serde_json::to_string(requested.path())?,
                );
                web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
                    &DOMContentLoadedEventHandler::create(Box::new(move |view, _| {
                        let Some(view) = view else { return Ok(()) };
                        let mut raw = PWSTR::null();
                        view.Source(&mut raw)?;
                        let current = CoTaskMemPWSTR::from(raw).to_string();
                        if current != requested.as_str() {
                            return Ok(());
                        }
                        let result = output.clone();
                        view.ExecuteScript(
                            &HSTRING::from(&script),
                            &ExecuteScriptCompletedHandler::create(Box::new(
                                move |status, value| {
                                    if status.is_ok()
                                        && value.len() <= 8 * 1024 * 1024
                                        && let Ok(body) = serde_json::from_str::<String>(&value)
                                    {
                                        *result.borrow_mut() = Some(body);
                                    }
                                    Ok(())
                                },
                            )),
                        )
                    })),
                    &mut token,
                )?;
            }
            let reading = chapter.is_some();
            let buff_login = !reading && url == "https://mangabuff.ru/login";
            let card = chapter.as_ref().and_then(AccountChapter::buff_title);
            let verified = Rc::new(Cell::new(false));
            let mut last_check = None;
            let start_url = url::Url::parse(&url)?;
            let origin = start_url.origin().ascii_serialization();
            let lib_login = start_url.host_str().is_some_and(|host| {
                host == "mangalib.me" || sources::mangalib::SLASHLIB_HOSTS.contains(&host)
            });
            if buff_login || (card.is_some() && mode == Mode::Interactive) {
                let signed_in = verified.clone();
                let guest = Rc::new(Cell::new(false));
                web.add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |view, _| {
                        let Some(view) = view else { return Ok(()) };
                        let mut raw = PWSTR::null();
                        view.Source(&mut raw)?;
                        if !CoTaskMemPWSTR::from(raw).to_string().starts_with("https://mangabuff.ru/") {
                            return Ok(());
                        }
                        let flag = signed_in.clone();
                        let was_guest = guest.clone();
                        view.ExecuteScript(
                            w!("location.origin === 'https://mangabuff.ru' && [0,1,true,false].includes(window.isAuth) ? !!window.isAuth : null"),
                            &ExecuteScriptCompletedHandler::create(Box::new(move |status, value| {
                                if status.is_ok() {
                                    if value == "false" {
                                        was_guest.set(true);
                                    } else if value == "true" && (buff_login || was_guest.replace(false)) {
                                        flag.set(true);
                                    }
                                }
                                Ok(())
                            })),
                        )
                    })),
                    &mut token,
                )?;
            }
            let hint = if reading {
                tr!("Open the selected chapter", "Откройте выбранную главу")
            } else if buff_login {
                tr!(
                    "This window will close after sign-in",
                    "После входа окно закроется"
                )
            } else {
                tr!("Sign in on the website", "Войдите на сайте")
            };
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut ptr = PWSTR::null();
                        args.Uri(&mut ptr)?;
                        let raw = CoTaskMemPWSTR::from(ptr).to_string();
                        let url = url::Url::parse(&raw).ok();
                        if mode == Mode::Catalog
                            && !url.as_ref().is_some_and(|u| {
                                u.origin().ascii_serialization() == "https://com-x.life"
                            })
                        {
                            args.SetCancel(true)?;
                            return Ok(());
                        }
                        if let Some(host) = url
                            .as_ref()
                            .filter(|u| u.scheme() == "https")
                            .and_then(url::Url::host_str)
                        {
                            let _ = SetWindowTextW(
                                hwnd,
                                &HSTRING::from(format!("RustyManga   ·   {host}   ·   {hint}")),
                            );
                        } else {
                            args.SetCancel(true)?;
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let pages = Rc::new(RefCell::new(None));
            let missing = Rc::new(Cell::new(None));
            let denied = Rc::new(Cell::new(false));
            if let Some(chapter) = chapter {
                let target = pages.clone();
                let not_found = missing.clone();
                let no_access = denied.clone();
                web.cast::<ICoreWebView2_2>()?
                    .add_WebResourceResponseReceived(
                        &WebResourceResponseReceivedEventHandler::create(Box::new(
                            move |_, event| {
                                let Some(event) = event else { return Ok(()) };
                                let mut addr = PWSTR::null();
                                event.Request()?.Uri(&mut addr)?;
                                let path = CoTaskMemPWSTR::from(addr).to_string();
                                if !chapter.matches(&path) {
                                    return Ok(());
                                }
                                let response = event.Response()?;
                                let mut status = 0;
                                response.StatusCode(&mut status)?;
                                if matches!(status, 404 | 410) {
                                    not_found.set(Some(status));
                                }
                                if mode == Mode::Check && matches!(status, 401 | 403 | 429) {
                                    no_access.set(true);
                                }
                                if status != 200 {
                                    return Ok(());
                                }
                                let chapter = chapter.clone();
                                let result = target.clone();
                                let no_access = no_access.clone();
                                response.GetContent(
                                    &WebResourceResponseViewGetContentCompletedHandler::create(
                                        Box::new(move |status, stream| {
                                            if status.is_ok()
                                                && let Some(data) = stream.and_then(content)
                                            {
                                                let images = chapter.parse(&path, &data);
                                                if mode == Mode::Check && images.is_none() {
                                                    no_access.set(true);
                                                }
                                                *result.borrow_mut() = images;
                                            }
                                            Ok(())
                                        }),
                                    ),
                                )?;
                                Ok(())
                            },
                        )),
                        &mut token,
                    )?;
            }
            let mut bounds = RECT::default();
            GetClientRect(hwnd, &mut bounds)?;
            controller.SetBounds(bounds)?;
            controller.SetIsVisible(true)?;
            web.Navigate(&HSTRING::from(&url))?;
            let started = Instant::now();
            let mut shown = false;
            let mut recovered = None;
            let mut retried = false;
            let mut msg = MSG::default();
            if SetTimer(Some(hwnd), 1, 100, None) == 0 {
                return Err("Timer failed".into());
            }
            while !reply.is_closed()
                && pages.borrow().is_none()
                && catalog.borrow().is_none()
                && !denied.get()
            {
                if verified.get() {
                    if !reading {
                        break;
                    }
                    verified.set(false);
                    if recovered.is_some() && !retried {
                        retried = true;
                        web.Navigate(&HSTRING::from(&url))?;
                    }
                }
                if mode == Mode::Interactive
                    && !reading
                    && !buff_login
                    && last_check
                        .is_none_or(|at: Instant| at.elapsed() >= Duration::from_millis(850))
                {
                    last_check = Some(Instant::now());
                    let mut raw = PWSTR::null();
                    if web.Source(&mut raw).is_ok() {
                        let location = CoTaskMemPWSTR::from(raw).to_string();
                        if url::Url::parse(&location)
                            .is_ok_and(|u| u.origin().ascii_serialization() == origin)
                        {
                            let probe = format!(
                                r#"location.origin === {} && ({lib_login} ? document.documentElement.getAttribute('data-authorized') === 'true' : !!document.querySelector('a[href*="/logout"], form[action*="/logout"], header a[href*="/user/"][class*="avatar"], header [data-testid="user-menu"], header .user-avatar:not(.guest), .header__profile a[href*="/profile/"]'))"#,
                                serde_json::to_string(&origin)?
                            );
                            let flag = verified.clone();
                            let _ = web.ExecuteScript(
                                &HSTRING::from(probe),
                                &ExecuteScriptCompletedHandler::create(Box::new(
                                    move |status, value| {
                                        if status.is_ok() && value == "true" {
                                            flag.set(true)
                                        }
                                        Ok(())
                                    },
                                )),
                            );
                        }
                    }
                }
                if missing.get().is_some() {
                    if mode == Mode::Interactive
                        && recovered.is_none()
                        && let Some(card) = &card
                    {
                        recovered = missing.take();
                        web.Navigate(&HSTRING::from(card.as_str()))?;
                    } else {
                        break;
                    }
                }
                if mode == Mode::Interactive
                    && !shown
                    && (!reading || started.elapsed() > Duration::from_secs(2))
                {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    shown = true;
                }
                if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                    break;
                }
                if msg.message == WM_SIZE && msg.hwnd == hwnd {
                    GetClientRect(hwnd, &mut bounds)?;
                    controller.SetBounds(bounds)?;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = KillTimer(Some(hwnd), 1);
            let _ = controller.Close();
            Ok(if let Some(body) = catalog.take() {
                Outcome::Catalog(body)
            } else if let Some(pages) = pages.take() {
                Outcome::Pages(pages)
            } else if let Some(status) = missing.get().or(recovered) {
                Outcome::NotFound(status)
            } else if !reading && verified.get() {
                Outcome::Confirmed
            } else if !reading {
                Outcome::Unconfirmed
            } else {
                Outcome::Closed
            })
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use application::reader::Edition;
    use domain::{Chapter, MangaId, SourceId, Translation};

    #[test]
    fn com_catalog_accepts_only_search_and_title_pages() {
        let allowed = |s: &str| catalog_path(&url::Url::parse(s).unwrap());
        assert!(allowed("https://com-x.life/search/test"));
        assert!(allowed("https://com-x.life/search/test/page/2/"));
        assert!(allowed("https://com-x.life/123-title.html"));
        for url in [
            "https://example.org/123-title.html",
            "https://com-x.life/reader/1/2",
            "https://com-x.life/profile",
            "https://com-x.life/123-title.html?logout=1",
            "https://user@com-x.life/search/test",
            "https://com-x.life/_c",
        ] {
            assert!(!allowed(url));
        }
    }

    #[tokio::test]
    #[ignore = "uses the public Com-X catalog and a temporary guest WebView2 profile"]
    async fn com_catalog_guest() -> application::ports::SourceResult<()> {
        use application::ports::MangaSource;
        let profile = tempfile::tempdir()?;
        let site = com_source(profile.path().into(), None)?;
        let hits = site.search("Бэтмен", 1).await?;
        assert!(hits.has_next);
        let more = site.search("Бэтмен", 2).await?;
        assert!(!more.results.is_empty());
        let item = hits
            .results
            .first()
            .ok_or(tr!("No titles", "нет карточек"))?;
        assert_ne!(item.id, more.results[0].id);
        let slug = &item.id.external_id;
        assert!(catalog_path(&url::Url::parse(site.referer())?.join(slug)?));
        let chapters = site.get_chapters(slug).await?;
        assert!(!chapters.is_empty());
        assert!(!site.get_info(slug).await?.title.is_empty());
        let chapter = &chapters[0];
        let target = AccountChapter::new(Edition {
            chapter: std::sync::Arc::new(chapter.clone()),
            translation: chapter.translations[0].clone(),
        })
        .unwrap();
        let result = open(
            profile.path().into(),
            target.page.to_string(),
            Some(target),
            Mode::Check,
            None,
        )
        .await?;
        assert!(matches!(result,Outcome::Pages(pages) if !pages.is_empty()));
        Ok(())
    }

    #[tokio::test]
    #[ignore = "opens a live listed MangaBuff chapter in a fresh guest WebView2 profile"]
    async fn buff_guest_chapter_status() {
        let profile = tempfile::tempdir().unwrap();
        let target = AccountChapter::new(Edition {
            chapter: std::sync::Arc::new(Chapter {
                manga_id: MangaId {
                    source: SourceId::new("mangabuff"),
                    external_id: "/manga/laki-miya".into(),
                },
                external_id: "/manga/laki-miya/1/17".into(),
                number: "17".into(),
                volume: Some("1".into()),
                title: None,
                translations: vec![],
            }),
            translation: Translation {
                team: None,
                access: domain::Access::Open,
                external_id: String::new(),
            },
        })
        .unwrap();
        let result = open(
            profile.path().into(),
            target.page.to_string(),
            Some(target),
            Mode::Check,
            None,
        )
        .await
        .unwrap();
        assert!(matches!(result, Outcome::NotFound(404)));
    }
}
