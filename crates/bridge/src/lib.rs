mod transport;
use application::{
    library::Work,
    reader::{Bookmark, Library},
};
use serde::{Deserialize, Serialize};
pub use transport::*;
mod client;
pub use client::*;
#[cfg(test)]
mod tests;
use std::{
    io::{self, ErrorKind},
    path::Path,
};

#[derive(Serialize, Deserialize, Clone)]
struct Record {
    work: Work,
    mark: Option<Bookmark>,
    pins: Vec<Bookmark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desktop_tabs: Option<Vec<domain::SearchResult>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    tabs_only: bool,
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Snapshot(Vec<Record>);

impl Snapshot {
    pub fn from_library(lib: &Library) -> Self {
        let mut copy = lib.portable();
        for mark in lib.history.iter().chain(&lib.pins) {
            if copy.work(&mark.id).is_none() {
                copy.work_mut(&mark.item());
            }
        }
        let mut records = Vec::new();
        for w in copy.collection.works {
            let mut work = (*w).clone();
            work.known.clear();
            work.openings.clear();
            work.checked = false;
            work.fresh.clear();
            work.reader = None;
            work.exclude_splits = false;
            // Decoded page lists are local to the selected translation.
            work.last_page_count = 0;
            let mark = lib.history.iter().find(|m| w.matches(&m.id)).cloned();
            let pins = lib
                .pins
                .iter()
                .filter(|m| w.matches(&m.id))
                .cloned()
                .collect();
            records.push(Record {
                work,
                mark,
                pins,
                desktop_tabs: None,
                tabs_only: false,
            });
        }
        Self(records)
    }

    pub fn from_desktop(lib: &Library, tabs: Vec<domain::SearchResult>) -> Self {
        let mut snapshot = Self::from_library(lib);
        snapshot.set_tabs(tabs, lib.collection.desktop_tabs.first());
        snapshot
    }

    // Keep the existing array wire format. Only desktop publishes a tab list.
    // An empty library may still have open cards; its carrier is never imported as a work.
    fn set_tabs(
        &mut self,
        mut tabs: Vec<domain::SearchResult>,
        previous: Option<&domain::SearchResult>,
    ) {
        tabs.truncate(40);
        if self.0.is_empty()
            && let Some(item) = tabs.first().or(previous)
        {
            let work = Library::default().work_mut(item).clone();
            self.0.push(Record {
                work,
                mark: None,
                pins: Vec::new(),
                desktop_tabs: None,
                tabs_only: true,
            });
        }
        if let Some(first) = self.0.first_mut() {
            first.desktop_tabs = Some(tabs);
        }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Self::decode(&std::fs::read(path)?)
    }
    pub fn store(&self, path: &Path) -> io::Result<()> {
        let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
    fn decode(data: &[u8]) -> io::Result<Self> {
        let value: Self = serde_json::from_slice(data)?;
        if value.0.len() > 10000
            || value.0.iter().enumerate().any(|(i, r)| {
                r.desktop_tabs
                    .as_ref()
                    .is_some_and(|tabs| i != 0 || tabs.len() > 40)
                    || r.tabs_only && (i != 0 || r.desktop_tabs.is_none())
            })
            || value.0.iter().any(|r| {
                let invalid = |m: &Bookmark| !r.work.matches(&m.id) || m.page > 100000;
                r.work.uid.is_empty()
                    || r.work.aliases.len() > 64
                    || r.work.excluded.len() > 256
                    || r.work.excluded.iter().any(|id| r.work.matches(id))
                    || r.mark.as_ref().is_some_and(invalid)
                    || r.pins.iter().any(invalid)
            })
        {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(value)
    }

    fn matching(&self, item: &Work) -> Option<&Record> {
        self.0.iter().find(|r| {
            !r.tabs_only && (r.work.matches(&item.item.id) || item.matches(&r.work.item.id))
        })
    }
    pub fn apply(&self, lib: &mut Library) {
        if let Some(tabs) = self.0.first().and_then(|r| r.desktop_tabs.as_ref()) {
            lib.collection.desktop_tabs.clone_from(tabs);
        }
        for r in &self.0 {
            if r.tabs_only {
                continue;
            }
            for id in &r.work.excluded {
                if lib.work(&r.work.item.id).is_some_and(|w| w.matches(id)) {
                    lib.detach(&r.work.item, id);
                }
            }
            for id in &r.work.aliases {
                if lib.separated(&r.work.item.id, id) {
                    let _ = lib.attach(&r.work.item, id);
                }
            }
            let same_chapter =
                lib.find(&r.work.item.id)
                    .zip(r.mark.as_ref())
                    .is_some_and(|(old, new)| {
                        old.id == new.id
                            && old.volume == new.volume
                            && old.number == new.number
                            && old.preferred == new.preferred
                    });
            let w = lib.synced_work_mut(&r.work.item);
            for id in &r.work.excluded {
                if !w.matches(id) && !w.excluded.contains(id) {
                    w.excluded.push(id.clone());
                }
            }
            w.merge_rating(&r.work);
            w.merge_read_through(&r.work);
            w.status = r.work.status;
            w.folders.clone_from(&r.work.folders);
            w.watch = r.work.watch;
            w.wait_for = r.work.wait_for;
            w.offset = r.work.offset;
            if !same_chapter {
                w.last_page_count = 0;
            }
            w.last_read = r.work.last_read;
            if w.tags.is_empty() {
                w.tags.clone_from(&r.work.tags);
            }
            for alias in r.work.aliases.iter().chain([&r.work.item.id]) {
                if !w.matches(alias) {
                    w.aliases.push(alias.clone());
                }
            }
            let w = w.clone();
            lib.history.retain(|m| !w.matches(&m.id));
            lib.pins.retain(|m| !w.matches(&m.id));
            if let Some(mark) = &r.mark {
                let mut local = mark.clone();
                if w.item.id == local.id && !w.item.title.trim().is_empty() {
                    local.title.clone_from(&w.item.title);
                }
                lib.history.push(local);
            }
            lib.pins.extend(r.pins.iter().cloned());
        }
        lib.reconcile();
        let works = &lib.collection.works;
        lib.history.sort_by_cached_key(|m| {
            std::cmp::Reverse(
                works
                    .iter()
                    .find(|w| w.matches(&m.id))
                    .map_or(0, |w| w.last_read),
            )
        });
    }

    // A previous shared split distinguishes an intentional relink from an out-of-date peer.
    fn align_editions(&mut self, rules: &Snapshot, base: &Snapshot) {
        let splits = rules
            .0
            .iter()
            .flat_map(|r| r.work.excluded.iter().map(move |id| (&r.work.item, id)));
        let mut changed = None;
        for (seed, id) in splits {
            if self
                .0
                .iter()
                .any(|r| r.work.matches(&seed.id) && r.work.matches(id))
                && !base.separated(&seed.id, id)
            {
                changed
                    .get_or_insert_with(|| self.to_library())
                    .detach(seed, id);
            }
        }
        for r in &self.0 {
            for id in &r.work.excluded {
                if base.separated(&r.work.item.id, id)
                    && rules
                        .0
                        .iter()
                        .any(|other| other.work.matches(&r.work.item.id) && other.work.matches(id))
                {
                    let _ = changed
                        .get_or_insert_with(|| self.to_library())
                        .attach(&r.work.item, id);
                }
            }
        }
        if let Some(lib) = changed {
            *self = Self::from_library(&lib);
        }
    }

    fn to_library(&self) -> Library {
        let mut lib = Library::default();
        self.apply(&mut lib);
        lib
    }

    fn separated(&self, a: &domain::MangaId, b: &domain::MangaId) -> bool {
        self.0.iter().any(|r| {
            r.work.matches(a) && r.work.excluded.contains(b)
                || r.work.matches(b) && r.work.excluded.contains(a)
        })
    }

    pub fn merge(&mut self, incoming: &Snapshot, base: &Snapshot, authoritative: bool) {
        let tabs = incoming
            .0
            .first()
            .and_then(|r| r.desktop_tabs.clone())
            .or_else(|| self.0.first_mut().and_then(|r| r.desktop_tabs.take()));
        self.0.retain(|r| !r.tabs_only);
        self.merge_works(incoming, base, authoritative);
        if let Some(tabs) = tabs {
            self.set_tabs(
                tabs,
                incoming
                    .0
                    .first()
                    .or_else(|| base.0.first())
                    .map(|r| &r.work.item),
            );
        }
    }

    fn merge_works(&mut self, incoming: &Snapshot, base: &Snapshot, authoritative: bool) {
        let mut adjusted;
        let incoming = if self
            .0
            .iter()
            .chain(&incoming.0)
            .any(|r| !r.work.excluded.is_empty())
        {
            self.align_editions(incoming, base);
            adjusted = incoming.clone();
            adjusted.align_editions(self, base);
            &adjusted
        } else {
            incoming
        };
        for right in &incoming.0 {
            if right.tabs_only {
                continue;
            }
            let Some(left) = self.0.iter_mut().find(|r| {
                r.work.matches(&right.work.item.id) || right.work.matches(&r.work.item.id)
            }) else {
                let mut record = right.clone();
                record.desktop_tabs = None;
                self.0.push(record);
                continue;
            };
            left.work.fill_cover(&right.work.item);
            left.work.merge_rating(&right.work);
            left.work.merge_read_through(&right.work);
            let old = base.matching(&right.work);
            let take = |local_changed: bool, remote_changed: bool| {
                remote_changed
                    && (!local_changed
                        || !authoritative && right.work.last_read > left.work.last_read)
            };
            let position = |r: &Record| {
                (
                    r.work.last_read,
                    r.work.offset.to_bits(),
                    r.mark
                        .as_ref()
                        .map(|m| (m.volume.clone(), m.number.clone(), m.page)),
                )
            };
            let local = position(left);
            let remote = position(right);
            let old_pos = old.map(position);
            let favorite = |r: &Record| r.mark.as_ref().is_some_and(|m| m.favorite);
            let fav = if old.is_some_and(|r| favorite(r) == favorite(left)) {
                favorite(right)
            } else if old.is_none() {
                favorite(left) || favorite(right)
            } else {
                favorite(left)
            };
            if take(
                old_pos.as_ref() != Some(&local),
                old_pos.as_ref() != Some(&remote),
            ) || (left.mark.is_none() && right.mark.is_some() && old.is_none())
            {
                left.mark.clone_from(&right.mark);
                left.work.last_read = right.work.last_read;
                left.work.offset = right.work.offset;
            }
            if let Some(m) = &mut left.mark {
                m.favorite = fav;
            }
            if let Some(before) = old {
                if left.work.status == before.work.status {
                    left.work.status = right.work.status;
                }
                if left.work.wait_for == before.work.wait_for {
                    left.work.wait_for = right.work.wait_for;
                }
                if left.work.watch == before.work.watch {
                    left.work.watch = right.work.watch;
                }
                left.work
                    .folders
                    .retain(|v| !before.work.folders.contains(v) || right.work.folders.contains(v));
                left.pins
                    .retain(|p| !has_pin(&before.pins, p) || has_pin(&right.pins, p));
            } else if !authoritative {
                left.work.wait_for = left.work.wait_for.max(right.work.wait_for);
                left.work.watch |= right.work.watch;
                if right.work.last_read > local.0 {
                    left.work.status = right.work.status;
                }
            }
            for name in &right.work.folders {
                if !left.work.folders.contains(name)
                    && !old.is_some_and(|r| r.work.folders.contains(name))
                {
                    left.work.folders.push(name.clone());
                }
            }
            for id in &right.work.excluded {
                if !left.work.matches(id) && !left.work.excluded.contains(id) {
                    left.work.excluded.push(id.clone());
                }
            }
            for alias in right.work.aliases.iter().chain([&right.work.item.id]) {
                if !left.work.matches(alias) {
                    left.work.aliases.push(alias.clone());
                }
            }
            for pin in &right.pins {
                if !has_pin(&left.pins, pin) && !old.is_some_and(|r| has_pin(&r.pins, pin)) {
                    left.pins.push(pin.clone());
                }
            }
        }
    }
}

fn has_pin(pins: &[Bookmark], mark: &Bookmark) -> bool {
    pins.iter()
        .any(|p| p.matches(&mark.id, &mark.number, mark.volume.as_deref(), mark.page))
}

pub fn exchange(endpoint: &Endpoint, local: &Snapshot, base: &Snapshot) -> io::Result<Snapshot> {
    let mut channel = endpoint.connect()?;
    channel.send(&serde_json::to_vec(local)?)?;
    channel.send(&serde_json::to_vec(base)?)?;
    Snapshot::decode(&channel.receive()?)
}

pub fn receive(
    mut channel: Channel,
    mut local: Snapshot,
    authoritative: bool,
    save: impl FnOnce(&Snapshot) -> io::Result<()>,
) -> io::Result<Snapshot> {
    let incoming = Snapshot::decode(&channel.receive()?)?;
    let base = Snapshot::decode(&channel.receive()?)?;
    local.merge(&incoming, &base, authoritative);
    let response = serde_json::to_vec(&local)?;
    save(&local)?;
    channel.send(&response)?;
    Ok(local)
}
