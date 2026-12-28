use super::{Book, Library, Status, Work};
use crate::catalog::{EditionIndex, compatible_format};
use crate::reader::{equivalent, known_kind, normalized, title_key};
use domain::{MangaId, SearchResult};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub(crate) fn compatible(a: &SearchResult, b: &SearchResult) -> bool {
    compatible_names(a, b, false)
}

fn compatible_names(a: &SearchResult, b: &SearchResult, catalog: bool) -> bool {
    if matches!((a.year, b.year), (Some(x), Some(y)) if x != y) {
        return false;
    }
    let original = |s: &SearchResult| {
        s.original_title
            .as_deref()
            .map(title_key)
            .filter(|s| !s.is_empty())
    };
    let (Some(x), Some(y)) = (original(a), original(b)) else {
        return true;
    };
    if x == y {
        return true;
    }
    // MangaLib may repeat the English title as the original, whereas ReManga
    // supplies a slash-separated list of aliases. Only accept that mismatch
    // with an independent, matching English field and no second native title.
    let (lib, alias, lib_row, re_row) = match (a.id.source.as_str(), b.id.source.as_str()) {
        ("mangalib" | "slashlib", "remanga") => (x, y, a, b),
        ("remanga", "mangalib" | "slashlib") => (y, x, b, a),
        _ => return false,
    };
    let (Some(en_a), Some(en_b)) = (&lib_row.english_title, &re_row.english_title) else {
        return false;
    };
    if !alias.contains(" / ")
        || !lib.chars().any(|c| c.is_ascii_alphabetic())
        || lib.chars().any(|c| c.is_alphabetic() && !c.is_ascii())
    {
        return false;
    }
    let en = title_key(en_a);
    // MangaLib also puts romanized names here. Require explicit evidence
    // from ReManga's aliases in addition to the two matching catalog titles.
    (lib == en && lib == title_key(en_b))
        || (catalog && en.contains(' ') && alias.split(" / ").any(|s| title_key(s) == en))
}

// Only relax the English article for the catalog. Personal library matching
// and automatic progress reconciliation keep their stricter rules.
fn catalog_title(a: &SearchResult, b: &SearchResult) -> bool {
    if equivalent(a, b) {
        return true;
    }
    let (Some(x), Some(y)) = (&a.english_title, &b.english_title) else {
        return false;
    };
    let (x, y) = (title_key(x), title_key(y));
    let x = x.strip_prefix("the ").unwrap_or(&x);
    let y = y.strip_prefix("the ").unwrap_or(&y);
    x == y
        && x.contains(' ')
        && a.title.split_whitespace().nth(1).is_some()
        && normalized(&a.title) == normalized(&b.title)
}

// A bare one-word title is weak evidence for merging personal data.
pub(super) fn same_title(a: &SearchResult, b: &SearchResult) -> bool {
    equivalent(a, b)
        && compatible(a, b)
        && (a.title.split_whitespace().nth(1).is_some()
            || a.year.is_some() && a.year == b.year
            || a.original_title
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
                && a.original_title == b.original_title)
}

fn union<T: Clone + Eq + std::hash::Hash>(to: &mut Vec<T>, from: &[T]) {
    let mut seen: HashSet<_> = to.iter().collect();
    let extra: Vec<_> = from.iter().filter(|v| seen.insert(v)).cloned().collect();
    to.extend(extra);
}

impl Work {
    pub fn ids(&self) -> impl Iterator<Item = &MangaId> {
        std::iter::once(&self.item.id).chain(&self.aliases)
    }
    fn link(&mut self, id: &MangaId) {
        if !self.matches(id) {
            self.aliases.push(id.clone());
        }
    }
    fn enrich(&mut self, item: &SearchResult) {
        self.fill_cover(item);
        if known_kind(&self.item.kind).is_none() {
            self.item.kind = known_kind(&item.kind).cloned();
        }
        self.item.year = self.item.year.or(item.year);
        self.item.english_title = self
            .item
            .english_title
            .take()
            .or_else(|| item.english_title.clone());
        self.item.original_title = self
            .item
            .original_title
            .take()
            .or_else(|| item.original_title.clone());
    }
    fn absorb(&mut self, other: &Work) {
        self.merge_rating(other);
        self.merge_read_through(other);
        self.exclude_splits |= other.exclude_splits;
        for id in other.ids() {
            self.link(id);
        }
        self.enrich(&other.item);
        union(&mut self.excluded, &other.excluded);
        if self.priority.is_none() {
            self.priority = other.priority.clone();
        }
        self.watch |= other.watch;
        self.wait_for = self.wait_for.max(other.wait_for);
        if self.openings.is_empty() {
            self.openings.clone_from(&other.openings);
        }
        self.checked |= other.checked;
        self.completed |= other.completed;
        self.updated = self.updated.max(other.updated);
        if self.status == Status::None {
            self.status = other.status;
        }
        if self.reader.is_none() {
            self.reader = other.reader.clone();
        }
        union(&mut self.folders, &other.folders);
        union(&mut self.tags, &other.tags);
        union(&mut self.known, &other.known);
        union(&mut self.fresh, &other.fresh);
    }
}

impl Library {
    pub fn link_existing(&mut self, item: &SearchResult) -> Option<usize> {
        let works = &mut self.collection.works;
        if let Some(i) = works.iter().position(|w| w.matches(&item.id)) {
            return Some(i);
        }
        let mut candidates = works
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.excluded.contains(&item.id) && same_title(&w.item, item));
        let (i, w) = candidates.next()?;
        if candidates.next().is_some() || w.ids().any(|id| id.source == item.id.source) {
            return None;
        }
        let w = Arc::make_mut(&mut works[i]);
        w.link(&item.id);
        w.enrich(item);
        Some(i)
    }

    pub(super) fn link_editions(&mut self, item: &SearchResult, book: &Book) {
        let ids: HashSet<_> = book
            .chapters
            .iter()
            .flat_map(|c| &c.editions)
            .map(|e| &e.chapter.manga_id)
            .collect();
        self.work_mut(item);
        let mut collision = false;
        for id in ids {
            if self.separated(&item.id, id) {
                continue;
            }
            if let Some(other) = self.work(id) {
                if other.matches(&item.id) {
                    continue;
                }
                if !compatible(&other.item, item) || !equivalent(&other.item, item) {
                    continue;
                }
                collision = true;
            }
            let w = self.work_mut(item);
            if !w.ids().any(|known| known.source == id.source) {
                w.link(id);
            }
        }
        if collision {
            self.reconcile();
        }
    }

    pub fn reconcile(&mut self) -> bool {
        let works = &mut self.collection.works;
        let mut groups = HashMap::<String, Vec<usize>>::new();
        let mut owners = HashMap::new();
        let mut links = Vec::new();
        for (i, w) in works.iter().enumerate() {
            groups.entry(title_key(&w.item.title)).or_default().push(i);
            for id in w.ids() {
                if let Some(prev) = owners.insert(id, i) {
                    links.push((prev, i));
                }
            }
        }
        for group in groups.values().filter(|g| g.len() > 1) {
            let mut sources = HashSet::new();
            if group
                .iter()
                .all(|&i| works[i].ids().all(|id| sources.insert(&id.source)))
                && group.iter().enumerate().all(|(n, &i)| {
                    group[..n].iter().all(|&j| {
                        !works[i].excludes(&works[j]) && same_title(&works[i].item, &works[j].item)
                    })
                })
            {
                links.extend(group[1..].iter().map(|&i| (group[0], i)));
            }
        }
        let mut changed = !links.is_empty();
        let mut progress = HashMap::new();
        let mut recent = vec![usize::MAX; works.len()];
        for (index, m) in self.history.iter().enumerate() {
            if let Some(&i) = owners.get(&m.id) {
                recent[i] = recent[i].min(index);
                progress.insert(m.id.clone(), works[i].last_read);
            }
        }
        drop(owners);
        if changed {
            let mut parent: Vec<_> = (0..works.len()).collect();
            let root = |mut i: usize, p: &[usize]| {
                while i != p[i] {
                    i = p[i];
                }
                i
            };
            for (a, b) in links {
                let (a, b) = (root(a, &parent), root(b, &parent));
                let rank = |i: usize| (works[i].last_read, std::cmp::Reverse(recent[i]));
                if rank(b) > rank(a) {
                    parent[a] = b;
                } else {
                    parent[b] = a;
                }
            }
            for i in 0..works.len() {
                let winner = root(i, &parent);
                if i != winner {
                    let other = works[i].clone();
                    Arc::make_mut(&mut works[winner]).absorb(&other);
                }
            }
            let mut index = 0;
            works.retain(|_| {
                index += 1;
                parent[index - 1] == index - 1
            });
        }
        let owners: HashMap<_, _> = works
            .iter()
            .enumerate()
            .flat_map(|(i, w)| w.ids().cloned().map(move |id| (id, i)))
            .collect();
        let mut positions = HashMap::<usize, usize>::new();
        let mut history = Vec::with_capacity(self.history.len());
        for mut mark in std::mem::take(&mut self.history) {
            if let Some(&i) = owners.get(&mark.id) {
                if let Some(&index) = positions.get(&i) {
                    changed = true;
                    let saved: &mut crate::reader::Bookmark = &mut history[index];
                    if progress.get(&mark.id) > progress.get(&saved.id) {
                        std::mem::swap(saved, &mut mark);
                    }
                    saved.favorite |= mark.favorite;
                    if (saved.number.as_str(), &saved.volume, saved.page)
                        != (mark.number.as_str(), &mark.volume, mark.page)
                        && !self.pins.iter().any(|p| {
                            p.matches(&mark.id, &mark.number, mark.volume.as_deref(), mark.page)
                        })
                    {
                        self.pins.push(mark);
                    }
                    continue;
                }
                positions.insert(i, history.len());
            }
            history.push(mark);
        }
        self.history = history;
        // A bookmark can predate the first successful metadata request.
        let mut covers = HashMap::new();
        for mark in self.history.iter().chain(&self.pins) {
            if let Some(url) = mark.cover.as_ref().filter(|v| !v.trim().is_empty()) {
                covers.entry(&mark.id).or_insert(url);
            }
        }
        let missing = |s: &Option<String>| s.as_deref().is_none_or(|v| v.trim().is_empty());
        for w in works.iter_mut() {
            if missing(&w.item.cover_url)
                && let Some(url) = covers.get(&w.item.id)
            {
                Arc::make_mut(w).item.cover_url = Some((*url).clone());
                changed = true;
            }
        }
        for mark in self.history.iter_mut().chain(&mut self.pins) {
            if missing(&mark.cover)
                && let Some(&i) = owners.get(&mark.id)
                && works[i].item.id == mark.id
                && !missing(&works[i].item.cover_url)
            {
                mark.cover.clone_from(&works[i].item.cover_url);
                changed = true;
            }
        }
        changed
    }
}

#[derive(Default)]
pub struct EditionPlan {
    pub direct: Vec<MangaId>,
    pub excluded: Vec<MangaId>,
}

impl Work {
    fn excludes(&self, other: &Work) -> bool {
        self.ids().any(|id| other.excluded.contains(id))
            || other.ids().any(|id| self.excluded.contains(id))
    }
}

impl Library {
    pub fn separated(&self, a: &MangaId, b: &MangaId) -> bool {
        self.work(a).is_some_and(|w| w.excluded.contains(b))
            || self.work(b).is_some_and(|w| w.excluded.contains(a))
    }

    pub fn edition_plan(&self, seed: &MangaId, candidates: &[MangaId]) -> EditionPlan {
        let mut direct = vec![seed.clone()];
        let mut excluded = vec![];
        if let Some(w) = self.work(seed) {
            union(&mut direct, &w.aliases);
            if !direct.contains(&w.item.id) {
                direct.push(w.item.id.clone());
            }
            excluded.clone_from(&w.excluded);
        }
        for w in &self.collection.works {
            if w.excluded.iter().any(|id| direct.contains(id)) {
                excluded.extend(w.ids().cloned());
            }
        }
        for id in candidates {
            if !direct.iter().any(|m| m.source == id.source) && !excluded.contains(id) {
                direct.push(id.clone());
            }
        }
        EditionPlan { direct, excluded }
    }

    pub fn attach(&mut self, seed: &SearchResult, id: &MangaId) -> Result<(), &'static str> {
        if seed.id.source == id.source {
            return Err("Выберите другой сайт");
        }
        let incoming = self.edition_plan(id, &[]).direct;
        let known = self.edition_plan(&seed.id, &[]).direct;
        if known.contains(id) {
            return Err("Источник уже подключён");
        }
        if known
            .iter()
            .any(|a| incoming.iter().any(|b| a.source == b.source && a != b))
        {
            return Err("Сначала отделите другую версию с этого сайта");
        }
        if let Some(w) = self.collection.works.iter_mut().find(|w| w.matches(id)) {
            Arc::make_mut(w).excluded.retain(|m| !known.contains(m));
        }
        let w = self.work_mut(seed);
        w.excluded.retain(|m| !incoming.contains(m));
        w.link(id);
        self.reconcile();
        Ok(())
    }

    pub fn detach(&mut self, seed: &SearchResult, id: &MangaId) -> bool {
        if seed.id.source == id.source || self.separated(&seed.id, id) {
            return false;
        }
        let restore = self
            .work(&seed.id)
            .is_some_and(|w| w.matches(id))
            .then(|| self.history.iter().find(|m| m.id == *id).map(|m| m.item()))
            .flatten();
        let w = self.work_mut(seed);
        if w.item.id == *id {
            w.item = seed.clone();
            w.aliases.retain(|x| x != &seed.id);
        }
        w.aliases.retain(|x| x != id);
        w.excluded.push(id.clone());
        if w.priority.as_ref().is_some_and(|p| p.source == id.source) {
            w.priority = None;
        }
        // Chapter keys from a detached translation must not generate notifications.
        w.checked = false;
        w.known.clear();
        w.fresh.clear();
        w.unread = 0;
        // A bookmark belongs to the edition it was created from.
        let (last, offset, status) = (w.last_read, w.offset, w.status);
        if restore.is_some() {
            w.last_read = 0;
            w.offset = 0.;
        }
        let retained: Vec<_> = w.ids().cloned().collect();
        for mark in self.history.iter_mut().chain(&mut self.pins) {
            if retained.contains(&mark.id)
                && mark
                    .preferred
                    .as_ref()
                    .is_some_and(|p| p.source == id.source)
            {
                mark.preferred = None;
            }
        }
        if let Some(item) = restore {
            let detached = self.work_mut(&item);
            detached.last_read = last;
            detached.offset = offset;
            detached.status = status;
        }
        true
    }

    /// Keep the first visible card stable while slower providers finish searching.
    pub fn group_results<'a>(&self, rows: &'a [SearchResult]) -> Vec<Vec<&'a SearchResult>> {
        self.group_catalog(rows, &EditionIndex::default())
    }

    pub fn group_catalog<'a>(
        &self,
        rows: &'a [SearchResult],
        index: &EditionIndex,
    ) -> Vec<Vec<&'a SearchResult>> {
        let owners: HashMap<_, _> = self
            .collection
            .works
            .iter()
            .flat_map(|w| w.ids().map(move |id| (id, w.as_ref())))
            .collect();
        let allows = |a: &SearchResult, b: &SearchResult| {
            !owners.get(&a.id).is_some_and(|w| {
                w.excluded.contains(&b.id)
                    || w.ids().any(|id| id.source == b.id.source && id != &b.id)
            })
        };
        let can_join = |a: &SearchResult, b: &SearchResult| {
            a.id.source != b.id.source && compatible_format(a, b) && allows(a, b) && allows(b, a)
        };
        let mut groups: Vec<Vec<&SearchResult>> = Vec::new();
        let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_work = HashMap::new();
        let mut seen = HashSet::new();
        let mut homonyms = HashMap::new();
        for row in rows {
            if seen.insert(&row.id) {
                homonyms
                    .entry((title_key(&row.title), &row.id.source))
                    .or_insert_with(Vec::new)
                    .push(row);
            }
        }
        // When stripping punctuation creates a collision within a site, use
        // exact spelling only if metadata also rules out all its other rows.
        let unique = |row: &SearchResult, other: &SearchResult, key: &str| {
            let Some(siblings) = homonyms.get(&(key.to_owned(), &row.id.source)) else {
                return false;
            };
            match siblings.as_slice() {
                [_] => true,
                [a, b] => {
                    normalized(&row.title) == normalized(&other.title)
                        && normalized(&a.title) != normalized(&b.title)
                        && !catalog_title(a, b)
                }
                _ => false,
            }
        };
        seen.clear();
        for row in rows {
            if !seen.insert(&row.id) {
                continue;
            }
            let key = title_key(&row.title);
            let work = owners.get(&row.id).copied();
            let exact = work.and_then(|w| by_work.get(&w.uid).copied());
            let indices = by_title.entry(key.clone()).or_default();
            let slot = exact
                .or_else(|| {
                    let mut possible = indices.iter().copied().filter(|&n| {
                        groups[n].iter().all(|other| {
                            can_join(other, row)
                                && unique(row, other, &key)
                                && unique(other, row, &key)
                                && catalog_title(other, row)
                                && compatible_names(other, row, true)
                                && !matches!((index.key(row), index.key(other)),(Some(a),Some(b)) if a!=b)
                        })
                    });
                    let first = possible.next()?;
                    possible.next().is_none().then_some(first)
                })
                .unwrap_or_else(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
            if !indices.contains(&slot) {
                indices.push(slot);
            }
            if let Some(w) = work {
                by_work.insert(&w.uid, slot);
            }
            groups[slot].push(row);
        }
        // A third site can share the localized name but omit the original.
        // Join complete groups only when every pair is compatible and the
        // original is unambiguous. Keep the order of the first appearances.
        let mut by_original: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, group) in groups.iter().enumerate() {
            let mut keys = group.iter().filter_map(|row| index.key(row));
            if let Some(first) = keys.next()
                && keys.all(|key| key == first)
            {
                by_original.entry(first).or_default().push(i);
            }
        }
        for positions in by_original.values().filter(|v| v.len() > 1) {
            if !positions.iter().enumerate().all(|(i, &left)| {
                positions[..i].iter().all(|&right| {
                    groups[left]
                        .iter()
                        .all(|a| groups[right].iter().all(|b| can_join(a, b)))
                })
            }) {
                continue;
            }
            for &i in &positions[1..] {
                let extra = std::mem::take(&mut groups[i]);
                groups[positions[0]].extend(extra);
            }
        }
        groups.retain(|group| !group.is_empty());
        groups
    }
}
