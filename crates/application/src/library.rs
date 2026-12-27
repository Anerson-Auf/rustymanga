pub mod home;
mod identity;
pub mod interests;
pub mod picks;
use crate::reader::{Book, Library, known_kind};
use domain::{MangaId, SearchResult};
pub use identity::EditionPlan;
pub(crate) use identity::compatible;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum Status {
    #[default]
    None,
    Reading,
    Planned,
    Finished,
    Paused,
    Dropped,
}

impl Status {
    pub const ALL: [Self; 6] = [
        Self::Reading,
        Self::Planned,
        Self::Finished,
        Self::Paused,
        Self::Dropped,
        Self::None,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Без статуса",
            Self::Reading => "Читаю",
            Self::Planned => "В планах",
            Self::Finished => "Прочитано",
            Self::Paused => "Отложено",
            Self::Dropped => "Брошено",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ReaderOptions {
    pub continuous: bool,
    pub native: bool,
    pub zoom: i32,
    pub double: bool,
    pub gap: u8,
    pub auto_hide: bool,
    pub night: u8,
    pub smooth: bool,
    pub speed: u16,
}
impl Default for ReaderOptions {
    fn default() -> Self {
        Self {
            continuous: false,
            native: false,
            zoom: 0,
            double: false,
            gap: 0,
            auto_hide: false,
            night: 0,
            smooth: true,
            speed: 100,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Work {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    personal_rating: Option<Box<interests::Rating>>,
    #[serde(default)]
    pub reader: Option<ReaderOptions>,
    pub uid: String,
    pub item: SearchResult,
    #[serde(default)]
    pub aliases: Vec<MangaId>,
    #[serde(default)]
    pub excluded: Vec<MangaId>,
    #[serde(default)]
    pub priority: Option<crate::reader::Preference>,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub watch: bool,
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub last_read: u64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub known: Vec<String>,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub fresh: Vec<String>,
    #[serde(default)]
    pub unread: usize,
    #[serde(default)]
    pub last_page_count: usize,
    #[serde(default)]
    pub offset: f32,
    #[serde(default)]
    pub completed: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Collection {
    pub tabs: Vec<SavedTab>,
    pub works: Vec<Arc<Work>>,
    pub activity: BTreeMap<u64, u32>,
    #[serde(default = "default_keys")]
    pub keys: [String; 4],
    pub tray: bool,
    pub dense: bool,
    pub home: home::HomeLayout,
    pub picks: picks::Preferences,
    pub backdrop: bool,
    pub downloads: crate::archive::Downloads,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedTab {
    pub item: SearchResult,
    pub pinned: bool,
    pub reading: bool,
}
impl Default for Collection {
    fn default() -> Self {
        Self {
            tabs: vec![],
            works: vec![],
            activity: BTreeMap::new(),
            keys: default_keys(),
            tray: false,
            dense: false,
            home: Default::default(),
            picks: Default::default(),
            backdrop: false,
            downloads: Default::default(),
        }
    }
}
fn default_keys() -> [String; 4] {
    ["b", "m", "s", "c"].map(String::from)
}
impl Work {
    // A linked edition can use a different CDN and Referer. Never copy its URL.
    pub fn fill_cover(&mut self, item: &SearchResult) {
        if self.item.id == item.id
            && self
                .item
                .cover_url
                .as_deref()
                .is_none_or(|url| url.trim().is_empty())
            && item
                .cover_url
                .as_deref()
                .is_some_and(|url| !url.trim().is_empty())
        {
            self.item.cover_url.clone_from(&item.cover_url);
        }
    }
    pub fn describe(&mut self, info: &domain::MangaInfo) {
        if self.needs_rating_terms() {
            self.fill_rating_terms(
                &info
                    .genres
                    .iter()
                    .map(|g| g.name.clone())
                    .collect::<Vec<_>>(),
                &info.tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
            );
        }
        self.tags = info
            .genres
            .iter()
            .map(|g| g.name.clone())
            .chain(info.tags.iter().map(|t| t.name.clone()))
            .collect();
        self.completed = info.completed;
        let kind = Some(info.kind.clone());
        if known_kind(&kind).is_some() {
            self.item.kind = kind;
        }
        if info.id == self.item.id && !info.cover_url.is_empty() {
            self.item.cover_url = Some(info.cover_url.clone());
        }
    }
    pub fn matches(&self, id: &MangaId) -> bool {
        self.item.id == *id || self.aliases.contains(id)
    }
    pub fn toggle_folder(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 48 {
            return;
        }
        if let Some(i) = self
            .folders
            .iter()
            .position(|x| x.to_lowercase() == name.to_lowercase())
        {
            self.folders.remove(i);
        } else {
            self.folders.push(name.to_owned())
        }
    }
}

impl Library {
    pub fn pick_tag(&self, category: usize) -> Option<&str> {
        let mut counts = BTreeMap::new();
        for w in self
            .collection
            .works
            .iter()
            .filter(|w| w.last_read > 0 && w.status != Status::Dropped)
        {
            for tag in w.tags.iter().take(6) {
                *counts.entry(tag.as_str()).or_insert(0) += 1;
            }
        }
        let favorite = counts
            .into_iter()
            .max_by_key(|(_, n)| *n)
            .map(|(tag, _)| tag);
        if category == 2 {
            return favorite;
        }
        self.history
            .iter()
            .filter_map(|m| self.work(&m.id))
            .find_map(|w| w.tags.get(if category == 1 { 1 } else { 0 }))
            .map(String::as_str)
            .or(favorite)
    }
    pub fn suggest<'a>(
        &self,
        category: usize,
        cached: impl Iterator<Item = &'a SearchResult>,
    ) -> (String, Vec<SearchResult>) {
        let tag = self.pick_tag(category);
        let mut rows = vec![];
        let mut seen = HashSet::new();
        let explanation = match category {
            3 => "Не открывали больше недели".into(),
            4 => "Осталось хотя бы 20 доступных глав".into(),
            5 => "Из вашей библиотеки · выпуск завершён".into(),
            _ => tag.map_or_else(
                || "Пока мало истории · популярное из обзора".to_string(),
                |t| format!("По вашей истории · #{t}"),
            ),
        };
        for w in &self.collection.works {
            if w.rating_only()
                || !self.filters.allows(w.item.kind.as_ref())
                || w.status == Status::Dropped
            {
                continue;
            }
            let matched = match category {
                3 => {
                    w.status == Status::Reading
                        && w.last_read > 0
                        && now().saturating_sub(w.last_read) > 604800
                }
                4 => w.unread >= 20 && w.status != Status::Finished,
                5 => w.completed,
                _ => w.last_read == 0 && tag.is_some_and(|t| w.tags.iter().any(|a| a == t)),
            };
            if matched && seen.insert(w.item.id.clone()) {
                rows.push(w.item.clone())
            }
        }
        if category < 3 {
            for t in cached {
                if self.filters.allows(t.kind.as_ref())
                    && self.work(&t.id).is_none_or(Work::rating_only)
                    && seen.insert(t.id.clone())
                {
                    rows.push(t.clone());
                }
            }
        }
        rows.sort_by_cached_key(|t| {
            std::cmp::Reverse(
                t.rating
                    .as_ref()
                    .and_then(|r| r.parse::<f32>().ok())
                    .map_or(0, |x| (x * 100.) as i32),
            )
        });
        (explanation, rows)
    }
    pub fn work(&self, id: &MangaId) -> Option<&Work> {
        self.collection
            .works
            .iter()
            .find(|x| x.matches(id))
            .map(AsRef::as_ref)
    }
    pub fn work_mut(&mut self, item: &SearchResult) -> &mut Work {
        let existing = self.link_existing(item);
        self.ensure_work(item, existing)
    }
    /// Synced records already carry their edition IDs. Do not infer identity from their titles.
    pub fn synced_work_mut(&mut self, item: &SearchResult) -> &mut Work {
        let existing = self
            .collection
            .works
            .iter()
            .position(|w| w.matches(&item.id));
        self.ensure_work(item, existing)
    }
    fn ensure_work(&mut self, item: &SearchResult, existing: Option<usize>) -> &mut Work {
        let works = &mut self.collection.works;
        let i = existing.unwrap_or_else(|| {
            works.push(Arc::new(Work {
                personal_rating: None,
                reader: None,
                uid: uuid::Uuid::new_v4().to_string(),
                item: item.clone(),
                aliases: vec![],
                excluded: vec![],
                priority: None,
                status: Status::None,
                folders: vec![],
                watch: false,
                updated: 0,
                last_read: 0,
                tags: vec![],
                known: vec![],
                checked: false,
                fresh: vec![],
                unread: 0,
                last_page_count: 0,
                offset: 0.,
                completed: false,
            }));
            works.len() - 1
        });
        let work = Arc::make_mut(&mut works[i]);
        work.fill_cover(item);
        work
    }
    pub fn track(&mut self, item: &SearchResult, book: &Book) -> usize {
        self.link_editions(item, book);
        let mark = self
            .find(&item.id)
            .map(|b| (b.volume.clone(), b.number.clone()));
        let mut present = vec![];
        let mut closed = HashSet::new();
        let mut unread = 0;
        let mut past = mark.is_none();
        for c in &book.chapters {
            if c.accessible() {
                present.push(chapter_key(c.volume.as_deref(), &c.number));
                if past {
                    unread += 1;
                }
            } else {
                closed.insert(chapter_key(c.volume.as_deref(), &c.number));
            }
            if mark
                .as_ref()
                .is_some_and(|(v, n)| n == &c.number && (c.volume.is_none() || v == &c.volume))
            {
                past = true;
            }
        }
        let w = self.work_mut(item);
        if book.chapters.is_empty() {
            return 0;
        }
        let initial = !w.checked && w.known.is_empty();
        // An unrelated catalogue failing its title search should not preserve stale
        // unread badges. A missing linked edition could still have a free version.
        let complete = !w.ids().any(|id| book.unavailable.contains(&id.source));
        if complete || unread > w.unread {
            w.unread = unread;
        }
        if complete && !closed.is_empty() {
            w.fresh.retain(|key| !closed.contains(key));
            w.known.retain(|key| !closed.contains(key));
        }
        w.checked = true;
        let known: HashSet<_> = w.known.iter().collect();
        let added: Vec<_> = present.into_iter().filter(|n| !known.contains(n)).collect();
        let n = added.len();
        if !initial && n > 0 {
            w.updated = now();
            if w.watch {
                w.fresh.extend(added.iter().cloned());
            }
        }
        w.known.extend(added);
        if initial { 0 } else { n }
    }
    pub fn track_page(
        &mut self,
        item: &SearchResult,
        book: &Book,
        chapter: usize,
        page: usize,
        y: f32,
    ) {
        let moved = self.find(&item.id).is_none_or(|m| {
            m.page != page
                || book
                    .chapters
                    .get(chapter)
                    .is_some_and(|c| c.number != m.number || c.volume != m.volume)
        });
        let day = now() / 86400;
        if moved {
            *self.collection.activity.entry(day).or_default() += 1;
        }
        let w = self.work_mut(item);
        if w.status == Status::None || w.status == Status::Planned {
            w.status = Status::Reading;
        }
        w.last_read = now();
        w.offset = y;
        w.unread = book
            .chapters
            .iter()
            .skip(chapter + 1)
            .filter(|c| c.accessible())
            .count();
        if !w.fresh.is_empty() {
            let seen: HashSet<_> = book
                .chapters
                .iter()
                .take(chapter + 1)
                .map(|c| chapter_key(c.volume.as_deref(), &c.number))
                .collect();
            w.fresh.retain(|c| !seen.contains(c));
        }
    }
}
pub fn chapter_key(volume: Option<&str>, number: &str) -> String {
    volume.map_or_else(|| number.to_owned(), |v| format!("{v}:{number}"))
}
