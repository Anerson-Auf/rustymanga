use super::{Book, Library, MangaId, SearchResult, Status, Work, identity::same_title, now};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Opening {
    pub volume: Option<String>,
    pub number: String,
    pub at: i64,
    pub team: String,
}

impl Work {
    pub fn waiting(&self) -> bool {
        self.watch && self.wait_for > 0
    }

    pub fn set_wait(&mut self, count: usize) {
        if count == 0 {
            self.wait_for = 0;
        } else if count > self.unread {
            self.watch = true;
            self.wait_for = count;
        }
    }

    pub(super) fn update_openings(
        &mut self,
        book: &Book,
        hidden: &HashMap<usize, usize>,
        complete: bool,
    ) {
        if complete {
            self.openings.clear();
        }
        let now = now() as i64;
        for (i, c) in book.chapters.iter().enumerate() {
            if !complete {
                self.openings
                    .retain(|d| d.number != c.number || d.volume != c.volume);
            }
            if hidden.contains_key(&i) || c.accessible() {
                continue;
            }
            if let Some((at, e)) = c
                .editions
                .iter()
                .filter_map(|e| {
                    e.translation
                        .access
                        .opens_at()
                        .filter(|at| *at > now)
                        .map(|at| (at, e))
                })
                .min_by_key(|(at, _)| *at)
            {
                self.openings.push(Opening {
                    volume: c.volume.clone(),
                    number: c.number.clone(),
                    at,
                    team: e.label(),
                });
            }
        }
    }
}

impl Library {
    pub fn calendar(&self) -> Vec<(SearchResult, Opening)> {
        let now = now() as i64;
        let mut result = Vec::new();
        for work in &self.collection.works {
            if work.watch
                || work.status != Status::None
                || work.last_read > 0
                || !work.folders.is_empty()
                || self.find(&work.item.id).is_some_and(|m| m.favorite)
            {
                result.extend(
                    work.openings
                        .iter()
                        .filter(|o| o.at > now)
                        .map(|o| (work.item.clone(), o.clone())),
                );
            }
        }
        result.sort_by_key(|(_, o)| o.at);
        result
    }

    pub fn dismissed(&self, item: &SearchResult) -> bool {
        self.dismissed_seed(item).is_some()
    }

    fn dismissed_seed(&self, item: &SearchResult) -> Option<&MangaId> {
        let c = &self.collection;
        if c.dismissed.is_empty() {
            return None;
        }
        if let Some(d) = c.dismissed.iter().find(|d| d.id == item.id) {
            return Some(&d.id);
        }
        if let Some((id, _)) = c
            .dismissed_ids
            .iter()
            .find(|(id, ids)| ids.contains(&item.id) && !self.separated(id, &item.id))
        {
            return Some(id);
        }
        let linked = self.work(&item.id);
        c.dismissed
            .iter()
            .find(|d| {
                linked.is_some_and(|w| w.matches(&d.id))
                    || (d.id.source != item.id.source
                        && crate::catalog::compatible_format(d, item)
                        && same_title(d, item)
                        && !self.separated(&d.id, &item.id))
            })
            .map(|d| &d.id)
    }

    pub fn restore_dismissed_item(&mut self, item: &SearchResult) {
        if let Some(id) = self.dismissed_seed(item).cloned() {
            self.restore_dismissed(&id);
        }
    }

    pub fn dismiss(&mut self, item: &SearchResult, aliases: Vec<MangaId>) {
        if self.dismissed(item) {
            return;
        }
        let ids = self.edition_plan(&item.id, &aliases).direct;
        self.collection.dismissed_ids.push((item.id.clone(), ids));
        self.collection.dismissed.push(item.clone());
    }

    pub fn restore_dismissed(&mut self, id: &MangaId) {
        self.collection.dismissed_ids.retain(|(seed, _)| seed != id);
        self.collection.dismissed.retain(|item| item.id != *id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{Edition, Entry};
    use domain::{Access, Chapter, SourceId, Translation};
    use std::sync::Arc;
    fn title(site: &str) -> SearchResult {
        SearchResult {
            id: MangaId {
                source: SourceId::new(site),
                external_id: "test".into(),
            },
            title: format!("Title {site}"),
            year: None,
            cover_url: None,
            original_title: None,
            english_title: None,
            kind: None,
            rating: None,
        }
    }

    fn chapter(item: &SearchResult, number: &str, at: Option<i64>) -> Entry {
        let translation = Translation {
            team: Some("Team".into()),
            access: at.map_or(Access::Open, |at| Access::Closed {
                paid: true,
                opens_at: Some(at),
            }),
            external_id: "t".into(),
        };
        let chapter = Arc::new(Chapter {
            manga_id: item.id.clone(),
            external_id: number.into(),
            number: number.into(),
            volume: None,
            title: None,
            translations: vec![translation.clone()],
        });
        Entry {
            number: number.into(),
            volume: None,
            editions: vec![Edition {
                chapter,
                translation,
            }],
        }
    }

    #[test]
    fn threshold_counts_only_available_chapters_once() {
        let mut lib = Library::default();
        let item = title("one");
        let at = now() as i64 + 86400;
        let mut book = Book {
            chapters: vec![chapter(&item, "1", None), chapter(&item, "2", Some(at))],
            ..Default::default()
        };
        lib.work_mut(&item).set_wait(3);
        assert_eq!(lib.track(&item, &book), 0);
        assert_eq!(lib.calendar()[0].1.at, at);
        book.chapters[1] = chapter(&item, "2", None);
        assert_eq!(lib.track(&item, &book), 0);
        assert!(lib.calendar().is_empty());
        assert!(lib.work(&item.id).unwrap().waiting());
        book.chapters.push(chapter(&item, "3", None));
        assert_eq!(lib.track(&item, &book), 3);
        assert!(!lib.work(&item.id).unwrap().waiting());
        assert_eq!(lib.work(&item.id).unwrap().fresh.len(), 3);
        assert_eq!(lib.track(&item, &book), 0);
    }

    #[test]
    fn dismiss_is_reversible_and_never_creates_history() {
        let mut lib = Library::default();
        let item = title("one");
        let other = title("two");
        lib.dismiss(&item, vec![other.id.clone()]);
        assert!(lib.dismissed(&other));
        assert!(!lib.unread_interest(&other));
        assert!(!lib.collection.hide_dismissed);
        assert!(lib.collection.works.is_empty());
        assert_eq!(lib.collection.dismissed.len(), 1);
        lib.restore_dismissed_item(&other);
        assert!(!lib.dismissed(&other));
    }
}
