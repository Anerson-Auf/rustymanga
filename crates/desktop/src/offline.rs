use super::*;
use application::archive::{Archive, Download, Writer};
use domain::{Chapter, ChapterPage, MangaId, Translation};
use std::{collections::VecDeque, path::PathBuf};

pub struct QueueItem {
    seed: SearchResult,
    entry: Entry,
    pref: Option<Preference>,
}
#[derive(Default)]
pub struct Offline {
    pub dir: PathBuf,
    pub queue: VecDeque<QueueItem>,
    pub job: Option<Job>,
    pub open_job: Option<Job>,
    pub paused: bool,
    pub message: String,
    pub select: Option<(usize, usize)>,
    pub confirm: Option<String>,
    pub start: usize,
    pub active: Option<(MangaId, String, Option<String>)>,
}
async fn save(
    dir: PathBuf,
    budget: u64,
    reg: Arc<SourceRegistry>,
    images: Arc<ImageEngine>,
    q: QueueItem,
) -> Result<Download, String> {
    let r = resolve(&reg, &q.entry, q.pref.as_ref(), None)
        .await
        .map_err(|_| {
            format_ui!(
                "Chapter {} can’t be downloaded",
                "Глава {} недоступна для загрузки",
                q.entry.number
            )
        })?;
    let team = q.entry.editions[r.edition].identity();
    let mut record = Download {
        id: uuid::Uuid::new_v4().to_string(),
        team,
        bytes: 0,
        seed: q.seed,
        number: q.entry.number,
        volume: q.entry.volume,
    };
    let path = record.path(&dir).unwrap();
    let mut zip = Writer::new(&dir, budget).map_err(|e| e.to_string())?;
    for page in r.pages {
        let file = images
            .page_source(&page.image_url, r.referer, Priority::Neighbor)
            .await?;
        zip = tokio::task::spawn_blocking(move || {
            let bytes = file.original();
            let ext = match image::guess_format(bytes).ok() {
                Some(image::ImageFormat::Jpeg) => "jpg",
                Some(image::ImageFormat::Png) => "png",
                Some(image::ImageFormat::WebP) => "webp",
                Some(image::ImageFormat::Gif) => "gif",
                _ => {
                    return Err(tr!(
                        "Unsupported image format",
                        "Неподдерживаемый формат изображения"
                    )
                    .to_owned());
                }
            };
            zip.add(bytes, ext).map_err(|e| e.to_string())?;
            Ok(zip)
        })
        .await
        .map_err(|e| e.to_string())??;
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    record.bytes = tokio::task::spawn_blocking(move || zip.finish(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    Ok(record)
}
impl Shell {
    pub fn enqueue(&mut self, first: usize, last: usize, cx: &mut Cx) {
        let Some(t) = self.tabs.iter().find(|t| Some(t.id) == self.active) else {
            return;
        };
        let Some(book) = &t.book else { return };
        if t.archive.is_some() || t.seed.id.source.as_str() == "local" {
            return;
        }
        let start = first.min(last);
        let end = first.max(last);
        let mut added = 0;
        for entry in book
            .chapters
            .iter()
            .enumerate()
            .take(end.saturating_add(1))
            .skip(start)
            .filter(|(i, e)| !t.rows.parents.contains_key(i) && e.accessible())
            .map(|(_, e)| e)
        {
            let same = |s: &SearchResult, n: &str, v: &Option<String>| {
                s.id == t.seed.id && n == entry.number && v == &entry.volume
            };
            if self
                .library
                .collection
                .downloads
                .saved
                .iter()
                .any(|x| same(&x.seed, &x.number, &x.volume))
                || self.offline.active.as_ref().is_some_and(|(id, n, v)| {
                    id == &t.seed.id && n == &entry.number && v == &entry.volume
                })
                || self
                    .offline
                    .queue
                    .iter()
                    .any(|x| same(&x.seed, &x.entry.number, &x.entry.volume))
            {
                continue;
            }
            self.offline.queue.push_back(QueueItem {
                seed: t.seed.clone(),
                entry: entry.clone(),
                pref: t.preferred.clone(),
            });
            added += 1
        }
        self.offline.select = None;
        self.offline.message = if added == 0 {
            tr!("No new chapters available", "Нет новых доступных глав").into()
        } else {
            format_ui!("Queued · {}", "В очереди · {}", self.offline.queue.len())
        };
        self.run_queue(cx);
        cx.notify()
    }
    pub fn run_queue(&mut self, cx: &mut Cx) {
        if self.offline.paused || self.offline.job.is_some() {
            return;
        }
        let d = &self.library.collection.downloads;
        let budget = (d.limit_gib.clamp(1, 64) << 30).saturating_sub(d.used());
        if budget == 0 {
            self.offline.message = tr!("Download limit reached", "Лимит загрузок исчерпан").into();
            self.offline.paused = true;
            return;
        }
        let Some(q) = self.offline.queue.pop_front() else {
            return;
        };
        self.offline.message = format_ui!(
            "Saving · {} · Ch. {}",
            "Сохраняем · {} · гл. {}",
            q.seed.title,
            q.entry.number
        );
        self.offline.active = Some((
            q.seed.id.clone(),
            q.entry.number.clone(),
            q.entry.volume.clone(),
        ));
        let task = save(
            self.offline.dir.clone(),
            budget,
            self.registry.clone(),
            self.images.clone(),
            q,
        );
        self.offline.job = Some(self.run(cx, task, |s, res, cx| {
            s.offline.active = None;
            s.offline.job = None;
            match res {
                Ok(file) => {
                    s.offline.message = format_ui!(
                        "Saved · {} · Ch. {}",
                        "Сохранено · {} · гл. {}",
                        file.seed.title,
                        file.number
                    );
                    s.library.collection.downloads.saved.insert(0, file);
                    s.persist(cx)
                }
                Err(msg) => {
                    s.offline.message = msg;
                    s.offline.paused = true
                }
            }
            s.run_queue(cx)
        }))
    }
    pub fn remove_download(&mut self, id: &str, cx: &mut Cx) {
        let d = &mut self.library.collection.downloads;
        if let Some(index) = d.saved.iter().position(|d| d.id == id)
            && let Some(path) = d.saved[index].path(&self.offline.dir)
        {
            if let Err(err) = std::fs::remove_file(path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                self.offline.message =
                    tr!("Couldn’t delete the archive", "Не удалось удалить архив").into();
                cx.notify();
                return;
            }
            d.saved.remove(index);
            self.offline.confirm = None;
            self.persist(cx)
        }
    }

    pub fn choose_local(&mut self, folder: bool, cx: &mut Cx) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(tr!("Open", "Открыть").into()),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = selection.await
                && let Some(path) = paths.pop()
            {
                let _ = weak.update(cx, |s, cx| s.local(path, None, cx));
            }
        })
        .detach();
    }
    pub fn open_saved(&mut self, file: Download, cx: &mut Cx) {
        if let Some(path) = file.path(&self.offline.dir) {
            self.local(path, Some(file), cx)
        }
    }
    pub fn local(&mut self, path: PathBuf, record: Option<Download>, cx: &mut Cx) {
        let external_id = record
            .as_ref()
            .map(|f| f.id.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let name = record.as_ref().map_or_else(
            || {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            },
            |d| format_ui!("{} · Ch. {}", "{} · Гл. {}", d.seed.title, d.number),
        );
        let number = record
            .as_ref()
            .map_or_else(|| "1".to_string(), |d| d.number.clone());
        let item = MangaId {
            source: SourceId::new("local"),
            external_id,
        };
        if let Some(t) = self.tabs.iter().find(|t| t.seed.id == item) {
            self.activate(t.id, cx);
            return;
        }
        self.offline.message = tr!("Opening pages…", "Открываем страницы…").into();
        self.offline.open_job = Some(self.run(
            cx,
            async move { tokio::task::spawn_blocking(move || Archive::open(path)).await },
            move |s, result, cx| {
                let Ok(Ok(archive)) = result else {
                    s.offline.message = tr!(
                        "Couldn’t read this folder or archive. Check the format and permissions.",
                        "Не удалось прочитать архив или папку. Проверьте формат и доступ."
                    )
                    .into();
                    return;
                };
                s.offline.message.clear();
                let seed = SearchResult {
                    id: item.clone(),
                    title: name,
                    kind: None,
                    original_title: None,
                    english_title: None,
                    year: None,
                    rating: None,
                    cover_url: None,
                };
                let book = Book {
                    chapters: merge(vec![Chapter {
                        manga_id: item,
                        external_id: "1".into(),
                        title: None,
                        volume: None,
                        number,
                        translations: vec![Translation {
                            team: Some(tr!("On disk", "На диске").to_string()),
                            access: domain::Access::Open,
                            external_id: String::new(),
                        }],
                    }]),
                    ..Default::default()
                };
                let reading = Reading {
                    edition: 0,
                    referer: "",
                    pages: (0..archive.count())
                        .map(|i| ChapterPage {
                            index: i as u32,
                            image_url: String::new(),
                            width: None,
                            height: None,
                        })
                        .collect(),
                };
                s.serial += 1;
                s.tabs.push(Tab {
                    id: s.serial,
                    seed,
                    book: Some(Arc::new(book)),
                    discovering: false,
                    info: None,
                    all_credits: false,
                    show_closed: false,
                    rows: ChapterRows::default(),
                    chapter: 0,
                    reading: Some(reading),
                    page: 0,
                    preferred: None,
                    jump: None,
                    private: false,
                    session: Session::Normal,
                    denied: None,
                    error: None,
                    busy: false,
                    rev: 0,
                    _info_job: None,
                    discovery_job: None,
                    load: None,
                    scroll: UniformListScrollHandle::new(),
                    viewport: ScrollHandle::new(),
                    y: 0.,
                    x: 0.,
                    archive: Some(Arc::new(archive)),
                    fixed: false,
                    suspended: false,
                    reopen: false,
                });
                s.activate(s.serial, cx)
            },
        ));
        cx.notify()
    }
    pub fn after_open(&mut self, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        if t.archive.is_some() || t.private || t.session.temporary() {
            return;
        }
        let Some(book) = &t.book else { return };
        let index = t.chapter;
        let d = &self.library.collection.downloads;
        let count = d.auto.min(5) as usize;
        if d.delete_read
            && let Some(previous) = t.adjacent(-1)
        {
            let prev = &book.chapters[previous];
            if let Some(old) = d.saved.iter().find(|v| {
                v.seed.id == t.seed.id && v.number == prev.number && v.volume == prev.volume
            }) && self
                .library
                .find(&t.seed.id)
                .is_some_and(|m| m.number == prev.number && m.volume == prev.volume)
            {
                let id = old.id.clone();
                self.remove_download(&id, cx);
            }
        }
        if count > 0 {
            let Some(t) = self.tab() else { return };
            let Some(book) = &t.book else { return };
            if let Some(end) = (index + 1..book.chapters.len())
                .filter(|i| !t.rows.parents.contains_key(i))
                .take(count)
                .last()
            {
                self.enqueue(index + 1, end, cx)
            }
        }
    }
}
