use crate::{
    SourceRegistry,
    ports::{MangaSource, SourceResult},
};
use domain::*;
use futures::{StreamExt, stream::FuturesUnordered};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::time::timeout;

pub fn normalized(title: &str) -> String {
    title
        .to_lowercase()
        .replace('ё', "е")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn title_key(title: &str) -> String {
    let name = normalized(title);
    let name = name
        .trim_end_matches(['!', '！', '?', '？', '.', '…'])
        .trim_end();
    // Keep the separator itself: "1-2" must not collide with "12".
    const DASHES: [char; 7] = ['-', '‐', '‑', '‒', '–', '—', '―'];
    if !name.contains(DASHES) {
        return name.to_owned();
    }
    name.split(DASHES)
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("-")
}

pub(crate) fn known_kind(kind: &Option<MangaKind>) -> Option<&MangaKind> {
    kind.as_ref()
        .filter(|k| !matches!(k, MangaKind::Other(s) if s.trim().is_empty()))
}

pub(crate) fn equivalent(item: &SearchResult, candidate: &SearchResult) -> bool {
    if let (Some(a), Some(b)) = (known_kind(&item.kind), known_kind(&candidate.kind))
        && a != b
    {
        return false;
    }
    let a = title_key(&item.title);
    let b = title_key(&candidate.title);
    if a.is_empty() || a != b {
        return false;
    }
    match (&item.english_title, &candidate.english_title) {
        (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => title_key(x) == title_key(y),
        _ => true,
    }
}

async fn match_title(
    source: &dyn MangaSource,
    seed: &SearchResult,
) -> SourceResult<Option<MangaId>> {
    if source.id() == seed.id.source {
        return Ok(Some(seed.id.clone()));
    }
    let page = source.search(&seed.title, 1).await?;
    let mut exact = page
        .results
        .into_iter()
        .filter(|item| equivalent(seed, item) && crate::library::compatible(seed, item));
    let item = exact.next();
    Ok(item.filter(|_| exact.next().is_none()).map(|item| item.id))
}

#[derive(Default)]
pub struct Book {
    pub chapters: Vec<Entry>,
    pub unavailable: Vec<SourceId>,
    pub source_counts: Vec<(SourceId, usize)>,
}

#[derive(Default)]
pub struct Coverage<'a> {
    pub first: Option<&'a str>,
    pub last: Option<&'a str>,
    pub total: usize,
    pub available: usize,
}

impl Book {
    /// Map redundant numeric parts to an open whole chapter. Merging sources
    /// can remove the display volume, so compare the original editions too.
    pub fn split_parents(&self) -> HashMap<usize, usize> {
        let mut whole = HashMap::new();
        for (i, row) in self.chapters.iter().enumerate() {
            if row.number.is_empty() || !row.number.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            for e in row
                .editions
                .iter()
                .filter(|e| !e.translation.access.locked())
            {
                whole.insert(
                    (
                        row.number.as_str(),
                        e.chapter.volume.as_deref().map(numeric),
                    ),
                    i,
                );
            }
        }
        let mut hidden = HashMap::new();
        for (i, row) in self.chapters.iter().enumerate() {
            let Some((base, part)) = row.number.split_once('.') else {
                continue;
            };
            if !part.bytes().all(|b| b.is_ascii_digit()) || part.trim_matches('0').is_empty() {
                continue;
            }
            // If editions disagree on volume, do not hide a potentially unique part.
            let mut parents = row.editions.iter().map(|e| {
                whole
                    .get(&(base, e.chapter.volume.as_deref().map(numeric)))
                    .copied()
            });
            if let Some(Some(parent)) = parents.next()
                && parents.all(|p| p == Some(parent))
            {
                hidden.insert(i, parent);
            }
        }
        hidden
    }

    pub fn coverage(&self, id: &MangaId) -> Coverage<'_> {
        let mut summary = Coverage::default();
        for row in &self.chapters {
            let mut versions = row
                .editions
                .iter()
                .filter(|v| &v.chapter.manga_id == id)
                .peekable();
            if versions.peek().is_none() {
                continue;
            }
            summary.first.get_or_insert(&row.number);
            summary.last = Some(&row.number);
            summary.total += 1;
            if versions.any(|e| !e.translation.access.locked()) {
                summary.available += 1;
            }
        }
        summary
    }
    pub fn locate(&self, version: &Edition) -> Option<(usize, usize)> {
        self.chapters.iter().enumerate().find_map(|(row, entry)| {
            entry
                .editions
                .iter()
                .position(|v| {
                    v.chapter.manga_id == version.chapter.manga_id
                        && v.chapter.external_id == version.chapter.external_id
                        && v.translation.external_id == version.translation.external_id
                })
                .map(|column| (row, column))
        })
    }
}
pub async fn discover(
    sources: Arc<SourceRegistry>,
    seed: &SearchResult,
    preview: impl Fn(Book) + Sync,
) -> Book {
    collect_sources(sources, seed, None, &Default::default(), preview).await
}

pub async fn retry_sources(
    sources: Arc<SourceRegistry>,
    seed: &SearchResult,
    previous: Arc<Book>,
) -> Book {
    collect_sources(sources, seed, Some(previous), &Default::default(), |_| {}).await
}

pub async fn collect_sources(
    sources: Arc<SourceRegistry>,
    seed: &SearchResult,
    previous: Option<Arc<Book>>,
    plan: &crate::library::EditionPlan,
    preview: impl Fn(Book) + Sync,
) -> Book {
    let mut providers: Vec<_> = sources
        .iter()
        .filter(|s| {
            previous
                .as_ref()
                .is_none_or(|book| book.unavailable.contains(&s.id()))
        })
        .cloned()
        .collect();
    providers.sort_by_key(|s| (s.id() != seed.id.source, s.id().as_str().to_owned()));
    let mut pending = providers
        .into_iter()
        .enumerate()
        .map(|(rank, source)| async move {
            let id = source.id();
            let result = timeout(Duration::from_secs(18), async {
                let manga = if let Some(known) = plan.direct.iter().find(|m| m.source == id) {
                    Some(known.clone())
                } else {
                    timeout(Duration::from_secs(10), match_title(source.as_ref(), seed)).await??
                };
                match manga.filter(|m| !plan.excluded.contains(m)) {
                    Some(manga) => source.get_chapters(&manga.external_id).await,
                    None => Ok(Vec::new()),
                }
            })
            .await;
            (rank, id, result)
        })
        .collect::<FuturesUnordered<_>>();
    let mut batches = BTreeMap::new();
    if let Some(prior) = previous.as_ref() {
        let mut seen = HashSet::new();
        let existing = prior
            .chapters
            .iter()
            .flat_map(|c| &c.editions)
            .filter(|v| seen.insert(Arc::as_ptr(&v.chapter)))
            .map(|v| v.chapter.clone())
            .collect::<Vec<_>>();
        batches.insert(0, existing);
    }
    let mut book = Book::default();
    let incremental = previous.is_none();
    while let Some((rank, id, result)) = pending.next().await {
        match result {
            Ok(Ok(rows)) if !rows.is_empty() => {
                batches.insert(rank + 1, rows.into_iter().map(Arc::new).collect::<Vec<_>>());
                if !incremental {
                    continue;
                }
                book.chapters = merge_shared(batches.values().flatten().cloned().collect());
                book.source_counts = counts(&book.chapters);
                if !pending.is_empty() {
                    preview(Book {
                        chapters: book.chapters.clone(),
                        source_counts: book.source_counts.clone(),
                        unavailable: book.unavailable.clone(),
                    });
                }
            }
            Ok(Ok(_)) => {}
            _ => book.unavailable.push(id),
        }
    }
    if !incremental {
        book.chapters = merge_shared(batches.into_values().flatten().collect());
        book.source_counts = counts(&book.chapters);
    }
    book
}

fn counts(chapters: &[Entry]) -> Vec<(SourceId, usize)> {
    let mut counts: Vec<(SourceId, usize)> = Vec::new();
    for entry in chapters {
        for (i, edition) in entry.choices() {
            if edition.translation.access.locked() {
                continue;
            }
            let id = &edition.chapter.manga_id.source;
            if entry.editions[..i].iter().any(|other| {
                &other.chapter.manga_id.source == id && !other.translation.access.locked()
            }) {
                continue;
            }
            if let Some((_, n)) = counts.iter_mut().find(|(s, _)| s == id) {
                *n += 1;
            } else {
                counts.push((id.clone(), 1));
            }
        }
    }
    counts
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preference {
    pub source: SourceId,
    pub branch: String,
    pub team: Option<String>,
}
#[derive(Debug, Clone)]
pub struct Edition {
    pub chapter: Arc<Chapter>,
    pub translation: Translation,
}
impl Edition {
    pub fn identity(&self) -> Preference {
        Preference {
            source: self.chapter.manga_id.source.clone(),
            branch: self.translation.external_id.clone(),
            team: self.translation.team.clone(),
        }
    }
    // Keep source values intact for matching saved preferences.
    pub fn team_label(&self) -> Option<String> {
        self.translation
            .team
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|name| {
                name.replace("&#39;", "'")
                    .replace("&apos;", "'")
                    .replace("&quot;", "\"")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&")
            })
    }
    pub fn label(&self) -> String {
        let source = self.chapter.manga_id.source.as_str();
        if let Some(name) = self.team_label() {
            format!("{name} · {source}")
        } else if !self.translation.external_id.is_empty() {
            format!("{source} #{}", self.translation.external_id)
        } else {
            source.to_string()
        }
    }
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub number: String,
    pub volume: Option<String>,
    pub editions: Vec<Edition>,
}
impl Entry {
    pub fn next_opening(&self) -> Option<i64> {
        if self.accessible() {
            return None;
        }
        self.editions
            .iter()
            .filter_map(|v| v.translation.access.opens_at())
            .min()
    }
    pub fn choices(&self) -> impl Iterator<Item = (usize, &Edition)> {
        let only_locked = !self.accessible();
        self.editions
            .iter()
            .enumerate()
            .filter(move |(_, e)| only_locked || !e.translation.access.locked())
    }
    pub fn accessible(&self) -> bool {
        self.editions.iter().any(|e| !e.translation.access.locked())
    }
    pub fn order(&self, preferred: Option<&Preference>) -> Vec<usize> {
        let mut candidates: Vec<_> = (0..self.editions.len())
            .filter(|&i| !self.editions[i].translation.access.locked())
            .collect();
        if let Some(p) = preferred {
            candidates.sort_by_key(|&i| {
                let key = self.editions[i].identity();
                if key == *p {
                    0
                } else if key.source == p.source && key.team.is_some() && key.team == p.team {
                    1
                } else if key.team.is_some() && key.team == p.team {
                    2
                } else if key.source == p.source {
                    3
                } else {
                    4
                }
            })
        }
        candidates
    }

    pub fn profile_order(
        &self,
        preferred: Option<&Preference>,
        manual: Option<usize>,
        accounts: &[SourceId],
    ) -> Vec<usize> {
        if let Some(i) = manual {
            return (i < self.editions.len()).then_some(i).into_iter().collect();
        }
        let mut candidates = self.order(preferred);
        candidates.extend(
            self.choices()
                .filter_map(|(i, e)| e.translation.access.locked().then_some(i)),
        );
        candidates.retain(|&i| accounts.contains(&self.editions[i].chapter.manga_id.source));
        candidates
    }
}

fn numeric(s: &str) -> String {
    let s = s.trim();
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return s.to_owned();
    }
    let n = whole.trim_start_matches('0');
    let n = if n.is_empty() { "0" } else { n };
    let f = frac.trim_end_matches('0');
    if f.is_empty() {
        n.to_string()
    } else {
        format!("{n}.{f}")
    }
}
pub(crate) fn key(n: &str) -> (u64, String) {
    let (a, b) = n.split_once('.').unwrap_or((n, ""));
    (a.parse().unwrap_or(u64::MAX), b.into())
}

pub fn merge(rows: Vec<Chapter>) -> Vec<Entry> {
    merge_shared(rows.into_iter().map(Arc::new).collect())
}

fn merge_shared(rows: Vec<Arc<Chapter>>) -> Vec<Entry> {
    // Volumes can be absent or different across scanlations. If any provider
    // restarts numbering, require volume agreement throughout this title.
    let mut seen = HashMap::new();
    let split = rows.iter().any(|ch| {
        let k = (&ch.manga_id, numeric(&ch.number));
        let v = ch.volume.as_deref().map(numeric);
        seen.insert(k, v.clone()).is_some_and(|old| old != v)
    });
    let mut map = BTreeMap::new();
    let mut used = HashSet::new();
    for ch in rows {
        let number = numeric(&ch.number);
        let volume = if split {
            ch.volume.as_deref().map(numeric)
        } else {
            None
        };
        let special = if key(&number).0 == u64::MAX {
            format!("{}:{}", ch.manga_id.source.as_str(), ch.external_id)
        } else {
            String::new()
        };
        let entry = map
            .entry((
                volume.as_deref().map(key),
                volume.clone(),
                key(&number),
                number.clone(),
                special,
            ))
            .or_insert_with(|| Entry {
                number,
                volume,
                editions: vec![],
            });
        for tr in &ch.translations {
            if used.insert((
                ch.manga_id.clone(),
                ch.external_id.clone(),
                tr.external_id.clone(),
            )) {
                entry.editions.push(Edition {
                    chapter: ch.clone(),
                    translation: tr.clone(),
                })
            }
        }
    }
    map.into_values()
        .filter(|e| !e.editions.is_empty())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Page(usize),
    Chapter { index: usize, from_end: bool },
}
pub fn step(
    chapter: usize,
    chapters: usize,
    page: usize,
    pages: usize,
    delta: isize,
) -> Option<Turn> {
    if chapter >= chapters || page >= pages || !matches!(delta, -1 | 1) {
        return None;
    }
    if let Some(next) = page.checked_add_signed(delta).filter(|p| *p < pages) {
        return Some(Turn::Page(next));
    }
    chapter
        .checked_add_signed(delta)
        .filter(|i| *i < chapters)
        .map(|index| Turn::Chapter {
            index,
            from_end: delta < 0,
        })
}
pub struct Reading {
    pub pages: Vec<ChapterPage>,
    pub edition: usize,
    pub referer: &'static str,
}
pub async fn resolve(
    sources: &SourceRegistry,
    entry: &Entry,
    preference: Option<&Preference>,
    manual: Option<usize>,
) -> SourceResult<Reading> {
    let order = manual
        .map(|i| vec![i])
        .unwrap_or_else(|| entry.order(preference));
    for i in order {
        let Some(e) = entry.editions.get(i) else {
            continue;
        };
        if e.translation.access.locked() {
            continue;
        }
        let Some(source) = sources.get(&e.chapter.manga_id.source) else {
            continue;
        };
        if let Ok(Ok(pages)) = timeout(
            Duration::from_secs(12),
            source.get_pages(&e.chapter, &e.translation),
        )
        .await
            && !pages.is_empty()
        {
            return Ok(Reading {
                pages,
                edition: i,
                referer: source.referer(),
            });
        }
    }
    Err("Нет доступного перевода этой главы".into())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: MangaId,
    pub title: String,
    pub cover: Option<String>,
    pub number: String,
    pub volume: Option<String>,
    pub page: usize,
    pub preferred: Option<Preference>,
    pub favorite: bool,
    #[serde(default)]
    pub kind: Option<domain::MangaKind>,
}
impl Bookmark {
    pub fn item(&self) -> SearchResult {
        SearchResult {
            id: self.id.clone(),
            title: self.title.clone(),
            cover_url: self.cover.clone(),
            original_title: None,
            english_title: None,
            rating: None,
            year: None,
            kind: self.kind.clone(),
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub collection: crate::library::Collection,
    pub history: Vec<Bookmark>,
    #[serde(default)]
    pub pins: Vec<Bookmark>,
    #[serde(default)]
    pub filters: crate::catalog::Filters,
    #[serde(default)]
    pub continuous: bool,
    #[serde(default)]
    pub snow: bool,
    #[serde(default)]
    pub zoom: i32,
    #[serde(default)]
    pub native_size: bool,
    #[serde(default)]
    pub accounts: Vec<SourceId>,
}
pub fn paged_offset(current: f32, delta: f32, height: f32, viewport: f32) -> f32 {
    (current + delta).clamp(0., (height - viewport).max(0.))
}

pub fn click_direction(fraction: f32) -> Option<isize> {
    if fraction <= 1. / 3. {
        Some(-1)
    } else if fraction >= 2. / 3. {
        Some(1)
    } else {
        None
    }
}
pub fn page_window(page: usize, count: usize) -> std::ops::Range<usize> {
    page.saturating_sub(1)..(page + 3).min(count)
}
impl Bookmark {
    pub fn matches(&self, id: &MangaId, chapter: &str, volume: Option<&str>, page: usize) -> bool {
        &self.id == id
            && self.number == chapter
            && self.volume.as_deref() == volume
            && self.page == page
    }
}
impl Library {
    pub fn find(&self, id: &MangaId) -> Option<&Bookmark> {
        self.history.iter().find(|x| &x.id == id).or_else(|| {
            let w = self.work(id)?;
            self.history.iter().find(|m| w.matches(&m.id))
        })
    }
    pub fn record(&mut self, mark: Bookmark) {
        let w = self.collection.works.iter().find(|w| w.matches(&mark.id));
        self.history
            .retain(|x| x.id != mark.id && !w.is_some_and(|w| w.matches(&x.id)));
        self.history.insert(0, mark);
        let mut left = 200;
        self.history.retain(|b| {
            b.favorite || {
                left -= 1;
                left >= 0
            }
        });
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(tmp.as_file_mut(), self)?;
        tmp.persist(path)?;
        Ok(())
    }
    pub fn read(path: &Path) -> std::io::Result<Self> {
        match std::fs::read(path) {
            Ok(data) => {
                if data.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[') {
                    Ok(Self {
                        history: serde_json::from_slice(&data)?,
                        ..Default::default()
                    })
                } else {
                    Ok(serde_json::from_slice(&data)?)
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(source: &str, number: &str, volume: &str, locked: bool) -> Chapter {
        Chapter {
            manga_id: MangaId {
                source: SourceId::new(source),
                external_id: "book".into(),
            },
            external_id: format!("{number}-{volume}"),
            number: number.into(),
            title: None,
            volume: Some(volume.into()),
            translations: vec![Translation {
                team: Some(source.into()),
                external_id: "1".into(),
                access: if locked {
                    domain::Access::Closed {
                        paid: false,
                        opens_at: None,
                    }
                } else {
                    domain::Access::Open
                },
            }],
        }
    }
    #[test]
    fn splits_require_an_open_whole_in_the_same_volume() {
        let book = Book {
            chapters: merge(vec![
                row("a", "2", "01", true),
                row("b", "2.0", "1", false),
                row("a", "2.1", "1", false),
                row("a", "2.2", "1", false),
                row("a", "2.3", "1", true),
                row("a", "2.extra", "1", false),
                row("a", "3", "1", true),
                row("a", "3.1", "1", false),
                row("a", "4.1", "1", false),
                row("a", "5", "1", false),
                row("a", "5.1", "2", false),
            ]),
            ..Default::default()
        };
        assert!(book.chapters.iter().all(|c| c.volume.is_none()));
        let mut hidden = book
            .split_parents()
            .into_iter()
            .map(|(i, j)| {
                (
                    book.chapters[i].number.as_str(),
                    book.chapters[j].number.as_str(),
                )
            })
            .collect::<Vec<_>>();
        hidden.sort();
        assert_eq!(hidden, [("2.1", "2"), ("2.2", "2"), ("2.3", "2")]);
    }

    #[test]
    fn skipped_chapters_stay_read_when_revisiting_and_filtering() {
        let chapters = (1..=21)
            .map(|i| row("a", &i.to_string(), "1", false))
            .chain([row("a", "21.1", "1", false), row("a", "22.1", "1", false)])
            .collect();
        let mut book = Book {
            chapters: merge(chapters),
            ..Default::default()
        };
        let mut state = Library::default();
        let mut mark = Bookmark {
            id: book.chapters[0].editions[0].chapter.manga_id.clone(),
            title: "Test".into(),
            number: "5".into(),
            volume: None,
            page: 0,
            preferred: None,
            cover: None,
            kind: None,
            favorite: false,
        };
        let item = mark.item();
        state.record(mark.clone());
        state.track(&item, &book);
        let work = state.work_mut(&item);
        work.watch = true;
        work.exclude_splits = true;
        work.fresh = ["6", "15", "20", "21", "21.1"].map(String::from).to_vec();
        state.track_page(&item, &book, 19, 0, 0.);
        state.track_page(&item, &book, 6, 3, 0.25);
        mark.number = "7".into();
        mark.page = 3;
        state.record(mark);
        let mut state: Library =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(state.find(&item.id).unwrap().number, "7");
        assert_eq!(state.track(&item, &book), 0);
        let work = state.work(&item.id).unwrap();
        assert_eq!(work.read_through_index(&book), Some(19));
        assert_eq!(work.unread, 2);
        assert_eq!(work.fresh, ["21"]);
        state.work_mut(&item).exclude_splits = false;
        assert_eq!(state.track(&item, &book), 0);
        assert_eq!(state.work(&item.id).unwrap().unread, 3);
        book.chapters
            .insert(7, merge(vec![row("a", "7.1", "1", false)]).remove(0));
        assert_eq!(state.track(&item, &book), 0);
        assert_eq!(state.work(&item.id).unwrap().fresh, ["21"]);
    }

    #[test]
    fn team_label_preserves_original_preference() {
        let mut chapter = row("remanga", "17", "1", false);
        let raw = "The Dead Man&#39;s Diary &amp; Co";
        chapter.translations[0].team = Some(raw.into());
        let chapters = merge(vec![chapter]);
        let version = &chapters[0].editions[0];
        assert_eq!(version.label(), "The Dead Man's Diary & Co · remanga");
        assert_eq!(version.identity().team.as_deref(), Some(raw));
    }
    #[test]
    fn coverage_counts_unique_rows_and_prefers_selected_team() {
        let mut a = row("a", "1", "1", false);
        a.translations.push(a.translations[0].clone());
        let id = a.manga_id.clone();
        let book = Book {
            chapters: merge(vec![
                a,
                row("a", "2", "1", true),
                row("b", "1", "1", false),
                row("b", "2", "1", false),
            ]),
            ..Default::default()
        };
        let c = book.coverage(&id);
        assert_eq!(
            (c.first, c.last, c.total, c.available),
            (Some("1"), Some("2"), 2, 1)
        );
        let p = Preference {
            source: SourceId::new("b"),
            team: Some("b".into()),
            branch: "1".into(),
        };
        for chapter in &book.chapters {
            let first = chapter.order(Some(&p))[0];
            assert_eq!(chapter.editions[first].identity(), p);
        }
    }

    #[test]
    fn chapter_counts_ignore_duplicate_teams() {
        let mut ch = row("buff", "17", "1", false);
        ch.translations.push(Translation {
            team: None,
            external_id: "2".into(),
            access: domain::Access::Open,
        });
        let entries = merge(vec![
            ch,
            row("remanga", "17", "1", true),
            row("buff", "18", "1", false),
        ]);
        assert_eq!(counts(&entries), vec![(SourceId::new("buff"), 2)]);
        assert_eq!(title_key("Лаки Мия!"), title_key("лаки  мия"));
        assert_ne!(title_key("Лаки Мия! 2"), title_key("Лаки Мия!"));
    }
    #[tokio::test]
    async fn retry_keeps_previous_editions_when_no_site_recovers() {
        let chapters = merge(vec![
            row("a", "1", "1", false),
            row("b", "1", "1", true),
            row("a", "2", "1", false),
        ]);
        let version = chapters[0].editions[1].clone();
        let prior = Arc::new(Book {
            source_counts: counts(&chapters),
            chapters,
            unavailable: vec![SourceId::new("missing")],
        });
        let seed = SearchResult {
            id: version.chapter.manga_id.clone(),
            title: "Тайтл".into(),
            original_title: None,
            english_title: None,
            cover_url: None,
            year: None,
            rating: None,
            kind: None,
        };
        let book = retry_sources(Arc::new(SourceRegistry::new()), &seed, prior.clone()).await;
        assert_eq!(book.locate(&version), Some((0, 1)));
        assert_eq!(book.source_counts, prior.source_counts);
    }
    #[test]
    fn profile_fallback_respects_the_selected_edition_and_chapter() {
        let entries = merge(vec![
            row("remanga", "17", "1", true),
            row("buff", "17", "1", false),
            row("other", "17", "1", false),
            row("other", "18", "1", false),
        ]);
        let entry = &entries[0];
        let profiles = ["remanga", "buff", "other"].map(SourceId::new);
        assert_eq!(entry.profile_order(None, None, &profiles), [1, 2]);
        let pref = entry.editions[2].identity();
        assert_eq!(entry.profile_order(Some(&pref), None, &profiles), [2, 1]);
        assert_eq!(entry.profile_order(None, None, &profiles[..2]), [1]);
        assert_eq!(entry.choices().map(|(i, _)| i).collect::<Vec<_>>(), [1, 2]);
        let locked = merge(vec![row("remanga", "17", "1", true)]);
        assert_eq!(locked[0].profile_order(None, None, &profiles), [0]);
        assert_eq!(entry.profile_order(None, Some(1), &[]), [1]);
        assert!(entry.profile_order(None, Some(3), &profiles).is_empty());
    }
    #[test]
    fn fill_gaps_and_fall_back() {
        let entries = merge(vec![
            row("a", "10", "1", true),
            row("b", "10.0", "2", false),
            row("b", "12", "1", false),
            row("a", "9.5", "1", false),
            row("a", "11", "1", false),
            row("b", "11", "1", false),
        ]);
        assert_eq!(
            entries
                .iter()
                .map(|e| e.number.as_str())
                .collect::<Vec<_>>(),
            ["9.5", "10", "11", "12"]
        );
        let pref = entries[1].editions[0].identity();
        assert_eq!(entries[1].order(Some(&pref)), [1]);
        assert_eq!(entries[2].order(Some(&pref)), [0, 1]);
        assert_eq!(
            entries[2].order(Some(&entries[2].editions[1].identity())),
            [1, 0]
        );
    }
    #[test]
    fn restrictions_reconcile_old_badges_and_notify_only_on_open() {
        let mut chapters = (1..=21)
            .map(|i| row("mangalib", &i.to_string(), "1", false))
            .collect::<Vec<_>>();
        let mut state = Library::default();
        let mark = Bookmark {
            id: chapters[0].manga_id.clone(),
            title: "Hero".into(),
            number: "14".into(),
            volume: None,
            page: 0,
            preferred: None,
            cover: None,
            kind: None,
            favorite: false,
        };
        let item = mark.item();
        state.record(mark);
        state.work_mut(&item).watch = true;
        let mut book = Book {
            chapters: merge(chapters.clone()),
            ..Default::default()
        };
        state.track(&item, &book);
        assert_eq!(state.work(&item.id).unwrap().unread, 7);
        state.work_mut(&item).fresh = vec!["15".into(), "21".into()];
        for c in chapters.iter_mut().skip(14) {
            c.translations[0].access = Access::Closed {
                paid: true,
                opens_at: Some(200),
            };
            c.translations.push(Translation {
                team: Some("other".into()),
                external_id: "2".into(),
                access: Access::Closed {
                    paid: true,
                    opens_at: Some(100),
                },
            });
        }
        book.chapters = merge(chapters.clone());
        book.unavailable.push(SourceId::new("unrelated"));
        assert_eq!(state.track(&item, &book), 0);
        let work = state.work(&item.id).unwrap();
        assert_eq!(work.unread, 0);
        assert!(work.fresh.is_empty());
        assert_eq!(work.known.len(), 14);
        assert_eq!(counts(&book.chapters), [(SourceId::new("mangalib"), 14)]);
        assert_eq!(book.chapters[14].next_opening(), Some(100));
        assert_eq!(book.chapters[14].choices().count(), 2);
        chapters[14].translations[1].access = Access::Open;
        book.chapters = merge(chapters);
        assert_eq!(book.chapters[14].next_opening(), None);
        assert_eq!(book.chapters[14].order(None), [1]);
        assert_eq!(state.track(&item, &book), 1);
        assert_eq!(state.track(&item, &book), 0);
        let work = state.work(&item.id).unwrap();
        assert_eq!(work.unread, 1);
        assert_eq!(work.fresh, ["15"]);
    }
    #[test]
    fn subscriptions_skip_paid_until_free_and_never_duplicate_on_retry() {
        let paid = row("remanga", "17", "1", true);
        let free = row("mangabuff", "17", "1", false);
        let item = SearchResult {
            id: paid.manga_id.clone(),
            title: "Лаки Мия".into(),
            original_title: None,
            english_title: None,
            cover_url: None,
            year: None,
            rating: None,
            kind: None,
        };
        let mut state = Library::default();
        state.work_mut(&item).watch = true;
        let mut book = Book {
            chapters: merge(vec![paid.clone()]),
            ..Default::default()
        };
        assert_eq!(state.track(&item, &book), 0);
        assert_eq!(state.work(&item.id).unwrap().unread, 0);
        book.chapters = merge(vec![paid.clone(), free.clone()]);
        assert_eq!(book.chapters[0].choices().count(), 1);
        assert_eq!(state.track(&item, &book), 1);
        assert_eq!(state.work(&free.manga_id).unwrap().fresh, ["17"]);
        book.chapters = merge(vec![paid.clone()]);
        book.unavailable.push(free.manga_id.source.clone());
        assert_eq!(state.track(&item, &book), 0);
        book.chapters = merge(vec![free, paid]);
        assert_eq!(state.track(&item, &book), 0);
        state.track_page(&item, &book, 0, 1, 0.32);
        assert!(state.work(&item.id).unwrap().fresh.is_empty());
    }
    #[test]
    fn repeated_numbers_do_not_cross_volumes() {
        let entries = merge(vec![
            row("a", "1", "1", true),
            row("a", "1", "2", false),
            row("b", "1", "2", false),
        ]);
        assert_eq!(entries.len(), 2);
        assert!(!entries[0].accessible());
        assert_eq!(entries[1].editions.len(), 2);
    }
    #[test]
    fn navigation_boundaries() {
        assert_eq!(
            step(1, 3, 0, 4, -1),
            Some(Turn::Chapter {
                index: 0,
                from_end: true
            })
        );
        assert_eq!(
            step(1, 3, 3, 4, 1),
            Some(Turn::Chapter {
                index: 2,
                from_end: false
            })
        );
        assert_eq!(step(1, 3, 0, 4, 1), Some(Turn::Page(1)));
        assert_eq!(step(2, 3, 3, 4, 1), None);
        assert_eq!(step(0, 3, 0, 4, -1), None);
    }
    #[test]
    fn late_chapters_preserve_open_edition_in_five_books() {
        let mut books = Vec::new();
        for n in 1..=5 {
            let source = format!("source{n}");
            let original = row(&source, "5", "1", false);
            let initial = merge(vec![original.clone()]);
            let later = Book {
                chapters: merge(vec![
                    row("other", "1", "1", false),
                    row("other", "5", "1", false),
                    original,
                ]),
                ..Default::default()
            };
            books.push((initial, later));
        }
        for (index, (initial, later)) in books.iter().enumerate() {
            assert_eq!(later.locate(&initial[0].editions[0]), Some((1, 1)));
            assert_eq!(later.locate(&books[(index + 1) % 5].0[0].editions[0]), None)
        }
    }
    #[test]
    fn paged_edges_and_scroll_limits() {
        assert_eq!(paged_offset(0., -500., 900., 600.), 0.);
        assert_eq!(paged_offset(300., 1000., 900., 600.), 300.);
        assert_eq!(paged_offset(50., 600., 250., 600.), 0.);
        assert_eq!(paged_offset(30., 50., 900., 600.), 80.);
        assert_eq!(click_direction(0.02), Some(-1));
        assert_eq!(click_direction(0.5), None);
        assert_eq!(click_direction(0.98), Some(1));
    }
    #[test]
    fn library_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("library.json");
        std::fs::write(&file, "[]").unwrap();
        let mut lib = Library::read(&file).unwrap();
        lib.continuous = true;
        assert_eq!(page_window(1, 100), 0..4);
        assert_eq!(page_window(99, 100), 98..100);
        let id = row("a", "1", "1", false).manga_id;
        for page in [1, 42] {
            lib.record(Bookmark {
                id: id.clone(),
                title: "Пример".into(),
                number: "1".into(),
                volume: None,
                page,
                preferred: None,
                kind: None,
                favorite: true,
                cover: None,
            });
            lib.save(&file).unwrap();
        }
        let loaded = Library::read(&file).unwrap();
        assert!(loaded.continuous);
        assert_eq!(loaded.history.len(), 1);
        assert_eq!(loaded.find(&id).unwrap().page, 42)
    }
}
