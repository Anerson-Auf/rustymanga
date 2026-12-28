#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use application::{SourceRegistry, reader::*};
use domain::{MangaInfo, SearchResult, SourceId};
use gpui_kit::{
    component::{
        Theme, ThemeMode, TitleBar,
        input::{Input, InputEvent, InputState},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use image_engine::{ImageEngine, PageSource, Priority};
use std::{collections::HashMap, sync::Arc};
use tokio::{runtime::Runtime, task::AbortHandle};
#[macro_use]
mod i18n;
mod actions;
mod browse;
#[cfg(windows)]
mod browser;
mod connection;
mod covers;
mod feed;
mod grid;
mod offline;
mod pages;
#[cfg(debug_assertions)]
mod probe;
mod session;
#[cfg(windows)]
mod tray;
mod updater;
mod updates;
#[cfg(windows)]
mod window_icon;
use application::catalog::{Facet, FacetFilter, FacetKind, Sort, kind_label};
use sources::remanga::{ReMangaSource, Shelf};
use updater::Update;
mod view;

type Cx<'a> = Context<'a, Shell>;
struct Job(AbortHandle, std::sync::Arc<()>);
impl Drop for Job {
    fn drop(&mut self) {
        self.0.abort()
    }
}
struct Texture {
    image: Arc<RenderImage>,
    ratio: f32,
}
fn texture(mut rgba: image::RgbaImage) -> Texture {
    let ratio = rgba.height() as f32 / rgba.width() as f32;
    image_engine::rgba_to_bgra(&mut rgba);
    let image = Arc::new(RenderImage::new([image::Frame::new(rgba)]));
    Texture { image, ratio }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Session {
    #[default]
    Normal,
    Private,
    TrialPending,
    Trial,
}

impl Session {
    fn temporary(self) -> bool {
        self != Self::Normal
    }
}

struct Tab {
    session: Session,
    id: usize,
    seed: SearchResult,
    book: Option<Arc<Book>>,
    discovering: bool,
    info: Option<MangaInfo>,
    all_credits: bool,
    show_closed: bool,
    rows: ChapterRows,
    fixed: bool,
    suspended: bool,
    reopen: bool,
    archive: Option<Arc<application::archive::Archive>>,
    chapter: usize,
    reading: Option<Reading>,
    page: usize,
    preferred: Option<Preference>,
    jump: Option<Bookmark>,
    private: bool,
    denied: Option<(Arc<Book>, usize)>,
    error: Option<String>,
    busy: bool,

    rev: usize,
    _info_job: Option<Job>,
    discovery_job: Option<Job>,
    load: Option<Job>,
    scroll: UniformListScrollHandle,
    viewport: ScrollHandle,
    y: f32,
    x: f32,
}
// Preserve the original chapter indices used by translation jobs, pins and downloads.
#[derive(Default)]
struct ChapterRows {
    exclude: bool,
    parents: HashMap<usize, usize>,
    all: Option<Arc<[usize]>>,
    open: Option<Arc<[usize]>>,
    closed: usize,
}

impl ChapterRows {
    fn new(book: &Book, exclude: bool) -> Self {
        let parents = if exclude {
            book.split_parents()
        } else {
            HashMap::new()
        };
        let visible = (0..book.chapters.len()).filter(|i| !parents.contains_key(i));
        let all = (!parents.is_empty()).then(|| visible.clone().collect());
        let open = visible
            .filter(|&i| book.chapters[i].accessible())
            .collect::<Vec<_>>();
        let closed = book.chapters.len() - parents.len() - open.len();
        let open = if closed == 0 { None } else { Some(open.into()) };
        Self {
            exclude,
            parents,
            all,
            open,
            closed,
        }
    }
    fn visible(&self, show_closed: bool) -> Option<&Arc<[usize]>> {
        if show_closed {
            self.all.as_ref()
        } else {
            self.open.as_ref().or(self.all.as_ref())
        }
    }
    fn adjacent(&self, chapter: usize, delta: isize, count: usize) -> Option<usize> {
        if !matches!(delta, -1 | 1) {
            return None;
        }
        let mut i = chapter.checked_add_signed(delta)?;
        while self.parents.contains_key(&i) {
            i = i.checked_add_signed(delta)?;
        }
        (i < count).then_some(i)
    }
    fn resume(&self, index: usize, page: usize) -> (usize, usize) {
        self.parents
            .get(&index)
            .map_or((index, page), |&parent| (parent, 0))
    }
}
impl Tab {
    fn row_position(&self, index: usize) -> usize {
        visible_position(
            self.rows.visible(self.show_closed).map(AsRef::as_ref),
            index,
        )
    }
    fn adjacent(&self, delta: isize) -> Option<usize> {
        self.rows
            .adjacent(self.chapter, delta, self.book.as_ref()?.chapters.len())
    }
}
fn visible_position(rows: Option<&[usize]>, index: usize) -> usize {
    rows.map_or(index, |r| {
        r.partition_point(|i| *i < index)
            .min(r.len().saturating_sub(1))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Home,
    Collections,
    Shelf,
    Pins,
    Catalog,
    History,
    Favorites,
    News,
    Library,
    Interests,
    Calendar,
    Dismissed,
    Picks,
    Downloads,
    Sources,
}
impl Section {
    fn mine(self) -> bool {
        view::home::primary(self) == Self::Library
    }
}
struct Shell {
    language: i18n::Language,
    language_error: bool,
    runtime: Arc<Runtime>,
    connection: connection::Connection,
    registry: Arc<SourceRegistry>,
    images: Arc<ImageEngine>,
    input: Entity<InputState>,
    library_input: Entity<InputState>,
    catalog_offset: usize,
    focus: FocusHandle,
    section: Section,
    landing: view::home::Landing,
    fox: Texture,
    controls: view::reader::Controls,
    menu: Option<view::tabs::Menu>,
    offline: offline::Offline,
    books: view::library::Shelves,
    search_name: Entity<InputState>,
    saved_open: bool,
    removing_search: Option<usize>,
    search_checks: HashMap<String, Job>,
    search_limit: Arc<tokio::sync::Semaphore>,
    search_failures: std::collections::HashSet<String>,
    folder_input: Entity<InputState>,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    feed_job: Option<Job>,
    feed_status: String,
    profiles: std::path::PathBuf,
    account_job: Option<Job>,
    account_status: Option<String>,
    verified: std::collections::HashSet<SourceId>,
    picker: view::picker::Picker,
    term_input: Entity<InputState>,
    shelves: Vec<Shelf>,
    collections: Vec<Shelf>,
    collection_page: u32,
    has_more: bool,
    loading: bool,
    home_job: Option<Job>,
    tag_job: Option<Job>,
    shelf: Option<Shelf>,
    shelf_job: Option<Job>,
    credit: Option<(SourceId, domain::manga::Credit)>,
    query: String,
    results: Vec<SearchResult>,
    editions: view::editions::Sources,
    pending: usize,
    failed: Vec<String>,
    batch: u32,
    more: bool,
    offset: usize,
    per_page: usize,
    search_id: usize,
    queries: Vec<Job>,
    tabs: Vec<Tab>,
    closed: Vec<view::tabs::Closed>,
    tab_scroll: ScrollHandle,
    active: Option<usize>,
    serial: usize,
    preview: view::preview::Preview,
    covers: HashMap<domain::MangaId, covers::Cover>,
    pages: HashMap<usize, Vec<Texture>>,
    originals: HashMap<usize, PageSource>,
    decode_window: Option<(usize, usize)>,
    dpi: f32,
    page_rev: usize,
    page_jobs: HashMap<usize, Job>,
    errors: HashMap<usize, String>,
    auto: Option<(f32, std::time::Instant)>,
    snow: Entity<view::Snow>,
    trash: Vec<Arc<RenderImage>>,
    library: Library,
    save: Option<tokio::sync::watch::Sender<Option<Library>>>,
    save_error: Arc<std::sync::atomic::AtomicBool>,
    sidebar: bool,
    update: Update,
    automatic_updates: bool,
    update_setting_error: bool,
}
fn main() {
    let base = std::env::var_os("RUSTYMANGA_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_local_dir()
                .expect("Local data directory")
                .join("RustyManga")
        });
    let language = i18n::Language::load(&base);
    language.activate();
    #[cfg(windows)]
    if browser::native_host() {
        return;
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--apply-update") {
        let _ = updates::windows::run_update_helper();
        return;
    }
    #[cfg(windows)]
    if std::env::args_os().len() == 1
        && updates::background_enabled()
        && updates::pending::available(&base)
        && updates::pending::launch(&base).is_ok()
    {
        return;
    }
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .enable_all()
            .build()
            .unwrap(),
    );
    let (mut store, lib) = match application::storage::Store::open(&base) {
        Ok((db, state)) => (Some(db), Ok(state)),
        Err(err) => (None, Err(err)),
    };
    let errors = Arc::new(std::sync::atomic::AtomicBool::new(lib.is_err()));
    let (tx, mut rx) = tokio::sync::watch::channel::<Option<Library>>(None);
    let save_runtime = runtime.clone();
    let failed = errors.clone();
    let writer = std::thread::spawn(move || {
        while save_runtime.block_on(rx.changed()).is_ok() {
            let Some(state) = rx.borrow_and_update().clone() else {
                continue;
            };
            failed.store(
                store.as_mut().is_none_or(|db| db.save(state).is_err()),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
    });
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_kit::component::set_locale(tr!("en", "ru"));
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let options = WindowOptions {
                window_min_size: Some(size(px(560.), px(460.))),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    if std::env::args().any(|v| v == "--compact") {
                        size(px(600.), px(680.))
                    } else {
                        size(px(1150.), px(790.))
                    },
                    cx,
                ))),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                #[cfg(windows)]
                window_icon::install(window);
                window.set_window_title("RustyManga");
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(tr!("Search by title", "Поиск по названию"))
                });
                let library_input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(tr!("Search my library", "Поиск в моём списке"))
                });
                cx.new(|cx: &mut Cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                        if let InputEvent::PressEnter { .. } = event {
                            let q = this.input.read(cx).value().to_string();
                            this.search(q, 1, cx)
                        }
                    })
                    .detach();
                    cx.subscribe(&library_input, |s, _, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Change) && s.section.mine() {
                            s.update_library_search(cx);
                        }
                    })
                    .detach();
                    let connection = connection::Connection::new(base.clone(), window, cx);
                    let (registry, images) = connection.clients().expect("HTTP clients");
                    let mut shell = Shell {
                        language,
                        language_error: false,
                        runtime,
                        registry,
                        images,
                        connection,
                        input,
                        library_input,
                        catalog_offset: 0,
                        focus,
                        section: Section::Home,
                        landing: Default::default(),
                        fox: texture(
                            image::load_from_memory(include_bytes!("../assets/fox.png"))
                                .expect("embedded icon")
                                .into_rgba8(),
                        ),
                        controls: Default::default(),
                        books: Default::default(),
                        menu: None,
                        offline: offline::Offline {
                            dir: base.join("Downloads"),
                            ..Default::default()
                        },
                        saved_open: false,
                        removing_search: None,
                        search_checks: Default::default(),
                        search_limit: Arc::new(tokio::sync::Semaphore::new(1)),
                        search_failures: Default::default(),
                        search_name: cx.new(|cx| {
                            InputState::new(window, cx)
                                .placeholder(tr!("Search name", "Название поиска"))
                        }),
                        folder_input: cx.new(|cx| {
                            InputState::new(window, cx)
                                .placeholder(tr!("New folder", "Новая папка"))
                        }),
                        #[cfg(windows)]
                        tray: tray::Tray::new(window),
                        feed_job: None,
                        feed_status: tr!(
                            "Select “Follow” on a title page",
                            "Выберите «Следить» в карточке"
                        )
                        .into(),
                        profiles: base.join("Profiles"),
                        account_job: None,
                        account_status: None,
                        verified: Default::default(),
                        picker: Default::default(),
                        term_input: cx.new(|cx| {
                            InputState::new(window, cx).placeholder(tr!(
                                "Search genres and tags",
                                "Поиск по жанрам и тегам"
                            ))
                        }),
                        shelves: vec![],
                        collections: vec![],
                        collection_page: 1,
                        has_more: false,
                        loading: false,
                        home_job: None,
                        tag_job: None,
                        shelf: None,
                        shelf_job: None,
                        credit: None,
                        query: String::new(),
                        results: vec![],
                        editions: view::editions::Sources::new(window, cx),
                        pending: 0,
                        failed: vec![],
                        batch: 1,
                        more: false,
                        offset: 0,
                        per_page: 1,
                        search_id: 0,
                        queries: vec![],
                        tabs: vec![],
                        closed: vec![],
                        tab_scroll: ScrollHandle::new(),
                        active: None,
                        serial: 0,
                        preview: Default::default(),
                        covers: HashMap::new(),
                        pages: HashMap::new(),
                        originals: HashMap::new(),
                        decode_window: None,
                        dpi: window.scale_factor(),
                        page_rev: 0,
                        page_jobs: HashMap::new(),
                        errors: HashMap::new(),
                        auto: None,
                        snow: cx.new(|_| view::Snow(std::time::Instant::now())),
                        trash: vec![],
                        save: lib.is_ok().then_some(tx),
                        library: lib.unwrap_or_default(),
                        save_error: errors,
                        sidebar: true,
                        update: Update::Idle,
                        automatic_updates: updates::pending::enabled(&base),
                        update_setting_error: false,
                    };
                    #[cfg(all(windows, debug_assertions))]
                    if std::env::args().any(|a| a == "--probe-tray")
                        && std::env::var_os("RUSTYMANGA_DATA_DIR").is_some()
                    {
                        let tray = shell.tray.as_ref().expect("tray not available");
                        tray.probe(cx);
                        return shell;
                    }
                    shell.watch_picker(cx);
                    cx.observe_window_activation(window, |s, w, cx| {
                        if w.is_window_active() {
                            s.restore_covers(cx);
                            w.refresh();
                        }
                    })
                    .detach();
                    shell.start_hide_timer(cx);
                    #[cfg(debug_assertions)]
                    if std::env::args().any(|a| a == "--probe-pages")
                        && std::env::var_os("RUSTYMANGA_DATA_DIR").is_some()
                    {
                        shell.probe(cx);
                        return shell;
                    }
                    #[cfg(windows)]
                    shell.listen_for_browser(cx);
                    if let Some(path) = std::env::args_os()
                        .nth(1)
                        .map(std::path::PathBuf::from)
                        .filter(|p| p.is_file() || p.is_dir())
                    {
                        shell.section = Section::Downloads;
                        shell.local(path, None, cx);
                    }
                    shell.resume_links(cx);
                    shell.restore_tabs();
                    shell.refresh_covers(cx);
                    shell.home(1, cx);
                    shell.schedule_feed(cx);
                    window.on_next_frame({
                        let weak = cx.weak_entity();
                        move |_, cx| {
                            let _ = weak.update(cx, |s, cx| s.start_updates(cx));
                        }
                    });
                    shell
                })
            })
            .detach_and_log_err(cx);
        });
    let _ = writer.join();
}
