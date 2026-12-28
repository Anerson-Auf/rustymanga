pub mod home;
mod identity;
mod reading;
mod searches;
pub use searches::SavedSearch;
pub use reading::Opening;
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
    #[serde(default)]
    pub exclude_splits: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read_through: Option<(Option<String>, String)>,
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
    pub wait_for: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Opening>,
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
    pub searches: Vec<SavedSearch>,
    pub desktop_tabs: Vec<SearchResult>,
    pub dismissed: Vec<SearchResult>,
    dismissed_ids: Vec<(MangaId, Vec<MangaId>)>,
    pub hide_dismissed: bool,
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
            searches: vec![],
            desktop_tabs: vec![],
            dismissed: vec![],
            dismissed_ids: vec![],
            hide_dismissed: false,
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
    // Resume position follows the last page opened. This separate boundary
    // only advances, including when a previously skipped chapter is published.
    fn advance_read_through(&mut self, volume: Option<&str>, number: &str) {
        use crate::reader::key;
        if number.is_empty() || key(number).0 == u64::MAX {
            return;
        }
        if let Some((v, n)) = &self.read_through {
            let order = match (volume, v.as_deref()) {
                (Some(a), Some(b)) => key(a).cmp(&key(b)),
                _ => std::cmp::Ordering::Equal,
            };
            if !order.then_with(|| key(number).cmp(&key(n))).is_gt() {
                return;
            }
        }
        self.read_through = Some((volume.map(str::to_owned), number.to_owned()));
    }

    pub fn merge_read_through(&mut self, other: &Self) {
        if let Some((volume, number)) = &other.read_through {
            self.advance_read_through(volume.as_deref(), number);
        }
    }

    pub fn read_through_index(&self, book: &Book) -> Option<usize> {
        use crate::reader::key;
        let (volume, number) = self.read_through.as_ref()?;
        let limit = key(number);
        // Chapter rows are sorted by the same numeric keys in reader::merge.
        book.chapters
            .partition_point(|c| {
                let order = match (&c.volume, volume) {
                    (Some(a), Some(b)) => key(a).cmp(&key(b)),
                    (Some(_), None) => return false,
                    _ => std::cmp::Ordering::Equal,
                };
                order.then_with(|| key(&c.number).cmp(&limit)).is_le()
            })
            .checked_sub(1)
    }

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
                exclude_splits: false,
                read_through: None,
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
                wait_for: 0,
                openings: vec![],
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
        let w = self.work_mut(item);
        if book.chapters.is_empty() {
            return 0;
        }
        let saved = mark.as_ref().and_then(|(v, n)| {
            book.chapters
                .iter()
                .position(|c| &c.number == n && (c.volume.is_none() || &c.volume == v))
        });
        if let Some(i) = saved {
            let c = &book.chapters[i];
            w.advance_read_through(c.volume.as_deref(), &c.number);
        }
        let through = w.read_through_index(book).max(saved);
        let hidden = if w.exclude_splits {
            book.split_parents()
        } else {
            Default::default()
        };
        let mut present = vec![];
        let mut closed = HashSet::new();
        let mut ignored = HashSet::new();
        let mut unread = 0;
        for (i, c) in book.chapters.iter().enumerate() {
            let key = chapter_key(c.volume.as_deref(), &c.number);
            if c.accessible() {
                if through.is_some_and(|last| i <= last) || hidden.contains_key(&i) {
                    ignored.insert(key.clone());
                } else {
                    unread += 1;
                }
                present.push(key);
            } else {
                closed.insert(key);
            }
        }
        w.fresh.retain(|key| !ignored.contains(key));
        let initial = !w.checked && w.known.is_empty();
        // An unrelated catalogue failing its title search should not preserve stale
        // unread badges. A missing linked edition could still have a free version.
        let complete = !w.ids().any(|id| book.unavailable.contains(&id.source));
        w.update_openings(book, &hidden, complete);
        if complete || unread > w.unread {
            w.unread = unread;
        }
        if complete && !closed.is_empty() {
            w.fresh.retain(|key| !closed.contains(key));
            w.known.retain(|key| !closed.contains(key));
        }
        w.checked = true;
        let reached = w.waiting() && unread >= w.wait_for;
        if reached {
            w.fresh = present
                .iter()
                .filter(|key| !ignored.contains(*key))
                .cloned()
                .collect();
        }
        let known: HashSet<_> = w.known.iter().collect();
        let added: Vec<_> = present.into_iter().filter(|n| !known.contains(n)).collect();
        // Remember hidden and previously skipped rows without reporting them
        // as updates when the reader changes the filter or a source recovers.
        let mut n = 0;
        for key in added {
            if !initial && !ignored.contains(&key) {
                n += 1;
                if w.watch && !reached {
                    w.fresh.push(key.clone());
                }
            }
            w.known.push(key);
        }
        if n > 0 {
            w.updated = now();
        }
        if w.waiting() {
            if unread < w.wait_for {
                return 0;
            }
            w.wait_for = 0;
            w.updated = now();
            return unread;
        }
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
        let Some(current) = book.chapters.get(chapter) else {
            return;
        };
        w.advance_read_through(current.volume.as_deref(), &current.number);
        let last = w.read_through_index(book).unwrap_or(chapter).max(chapter);
        let hidden = if w.exclude_splits {
            book.split_parents()
        } else {
            Default::default()
        };
        w.unread = book
            .chapters
            .iter()
            .enumerate()
            .skip(last + 1)
            .filter(|(i, c)| c.accessible() && !hidden.contains_key(i))
            .count();
        if !w.fresh.is_empty() {
            let seen: HashSet<_> = book
                .chapters
                .iter()
                .enumerate()
                .filter(|(i, _)| *i <= last || hidden.contains_key(i))
                .map(|(_, c)| chapter_key(c.volume.as_deref(), &c.number))
                .collect();
            w.fresh.retain(|c| !seen.contains(c));
        }
    }
}
pub fn chapter_key(volume: Option<&str>, number: &str) -> String {
    volume.map_or_else(|| number.to_owned(), |v| format!("{v}:{number}"))
}
