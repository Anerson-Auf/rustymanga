use super::{Library, Status, Work, compatible};
use crate::{
    SourceRegistry,
    catalog::{Facet, FacetFilter, FacetKind, Query, Sort},
    reader::{equivalent, normalized},
    timeline::Feed,
};
use domain::SearchResult;
use futures::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// A cleared score retains its revision so an older device cannot resurrect it.
// Keep typed terms separate from legacy Work.tags, which also contains genres.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Rating {
    score: Option<u8>,
    changed: u64,
    genres: Vec<String>,
    tags: Vec<String>,
}

impl Work {
    pub fn score(&self) -> Option<u8> {
        self.personal_rating
            .as_ref()?
            .score
            .filter(|n| (1..=10).contains(n))
    }
    pub fn has_rating_record(&self) -> bool {
        self.personal_rating.is_some()
    }
    // A standalone vote is not a request to add a title to a shelf or start reading.
    pub fn rating_only(&self) -> bool {
        self.has_rating_record()
            && self.status == Status::None
            && self.last_read == 0
            && !self.watch
            && self.folders.is_empty()
            && !self.checked
            && self.reader.is_none()
    }
    pub fn needs_rating_terms(&self) -> bool {
        self.score().is_some()
            && self
                .personal_rating
                .as_ref()
                .is_some_and(|r| r.genres.is_empty() && r.tags.is_empty())
    }
    pub fn fill_rating_terms(&mut self, genres: &[String], tags: &[String]) {
        if self.needs_rating_terms()
            && let Some(r) = &mut self.personal_rating
        {
            r.genres = genres.to_vec();
            r.tags = tags.to_vec();
        }
    }
    pub fn rate(&mut self, score: Option<u8>, genres: &[String], tags: &[String]) {
        if score.is_some_and(|n| !(1..=10).contains(&n)) {
            return;
        }
        if score == self.score() {
            self.fill_rating_terms(genres, tags);
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let mut rating = self.personal_rating.take().unwrap_or_else(|| {
            Box::new(Rating {
                score: None,
                changed: 0,
                genres: vec![],
                tags: vec![],
            })
        });
        rating.changed = now.max(rating.changed.saturating_add(1));
        rating.score = score;
        if score.is_none() {
            rating.genres.clear();
            rating.tags.clear();
        } else if !genres.is_empty() || !tags.is_empty() {
            rating.genres = genres.to_vec();
            rating.tags = tags.to_vec();
        }
        self.personal_rating = Some(rating);
    }
    pub fn merge_rating(&mut self, other: &Work) {
        let Some(incoming) = &other.personal_rating else {
            return;
        };
        if incoming.score != other.score() {
            return;
        }
        if self.personal_rating.as_ref().is_none_or(|current| {
            (incoming.changed, incoming.score) > (current.changed, current.score)
        }) {
            self.personal_rating = Some(incoming.clone());
        } else if incoming.score == self.score() {
            self.fill_rating_terms(&incoming.genres, &incoming.tags);
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Affinity {
    pub name: String,
    pub count: usize,
    pub average: f32,
    pub liked: usize,
}
impl Affinity {
    // Two neutral observations keep a single high score from dominating repeated likes.
    fn weight(&self) -> f32 {
        (self.average * self.count as f32 + 12.) / (self.count as f32 + 2.)
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Interests {
    pub rated: usize,
    pub average: f32,
    pub genres: Vec<Affinity>,
    pub tags: Vec<Affinity>,
}
impl Interests {
    fn queries(&self) -> Vec<(Facet, f32)> {
        let mut terms = Vec::new();
        for (kind, group) in [
            (FacetKind::Genre, &self.genres),
            (FacetKind::Tag, &self.tags),
        ] {
            for a in group
                .iter()
                .filter(|a| a.liked > 0 && a.average >= 7.)
                .take(2)
            {
                terms.push((
                    Facet {
                        kind,
                        name: a.name.clone(),
                    },
                    a.weight(),
                ));
            }
        }
        terms
    }
    pub fn can_suggest(&self) -> bool {
        !self.queries().is_empty()
    }
}

#[derive(Clone)]
pub struct Suggestion {
    pub item: SearchResult,
    pub reasons: Vec<Facet>,
}
#[derive(Default)]
pub struct InterestBatch {
    pub items: Vec<Suggestion>,
    pub failed: bool,
}

impl Library {
    pub fn interests(&self) -> Interests {
        let mut result = Interests::default();
        let mut groups = [BTreeMap::new(), BTreeMap::new()];
        for work in &self.collection.works {
            let (Some(score), Some(r)) = (work.score(), &work.personal_rating) else {
                continue;
            };
            result.rated += 1;
            result.average += f32::from(score);
            for (group, terms) in groups.iter_mut().zip([&r.genres, &r.tags]) {
                let mut seen = HashSet::new();
                for term in terms {
                    let key = normalized(term);
                    if key.is_empty() || !seen.insert(key.clone()) {
                        continue;
                    }
                    let a = group.entry(key).or_insert_with(|| Affinity {
                        name: term.trim().into(),
                        ..Default::default()
                    });
                    a.count += 1;
                    a.average += f32::from(score);
                    a.liked += usize::from(score >= 8);
                }
            }
        }
        result.average /= result.rated.max(1) as f32;
        let [genres, tags] = groups;
        for (group, out, tags) in [
            (genres, &mut result.genres, false),
            (tags, &mut result.tags, true),
        ] {
            for mut a in group.into_values() {
                a.average /= a.count as f32;
                out.push(a);
            }
            // Preserve all statistics, but break ties in favor of story tags over format.
            if tags {
                out.sort_by_cached_key(|a| {
                    matches!(
                        normalized(&a.name).as_str(),
                        "в цвете" | "веб" | "web" | "full color" | "full colour" | "цветное"
                    )
                });
            }
            out.sort_by(|a, b| {
                b.weight()
                    .total_cmp(&a.weight())
                    .then(b.liked.cmp(&a.liked))
            });
        }
        result
    }

    pub fn unread_interest(&self, item: &SearchResult) -> bool {
        if !self.filters.allows(item.kind.as_ref())
            || self.find(&item.id).is_some()
            || self.dismissed(item)
        {
            return false;
        }
        !self.collection.works.iter().any(|w| {
            let seen = w.score().is_some()
                || w.last_read > 0
                || !matches!(w.status, Status::None | Status::Planned);
            seen && (w.matches(&item.id)
                || (w.item.id.source != item.id.source
                    && !w.excluded.contains(&item.id)
                    && equivalent(&w.item, item)
                    && compatible(&w.item, item)))
        })
    }

    pub async fn interest_candidates(&self, registry: &SourceRegistry) -> InterestBatch {
        let mut filters = self.filters.clone();
        filters.sort = Sort::Rating;
        // Query each strong signal separately. A title matching multiple signals
        // rises to the top without requiring every site to support all of them.
        let requests = stream::iter(self.interests().queries())
            .map(|(facet, weight)| {
                let query = Query {
                    facets: vec![FacetFilter {
                        facet: facet.clone(),
                        excluded: false,
                    }],
                    ..Default::default()
                };
                let mut feed = Feed::new(registry, query, filters.clone(), false);
                async move {
                    let batch = tokio::time::timeout(Duration::from_secs(12), feed.next(12)).await;
                    (facet, weight, batch)
                }
            })
            .buffered(2);
        futures::pin_mut!(requests);
        let mut failed = false;
        let mut matches = vec![];
        while let Some((facet, weight, batch)) = requests.next().await {
            if let Ok(batch) = batch {
                failed |= !batch.failed.is_empty();
                matches.push((facet, weight, batch.results));
            } else {
                failed = true;
            }
        }
        InterestBatch {
            items: self.rank_interests(matches),
            failed,
        }
    }

    fn rank_interests(&self, matches: Vec<(Facet, f32, Vec<SearchResult>)>) -> Vec<Suggestion> {
        let mut reasons = HashMap::new();
        let mut all = vec![];
        for (facet, weight, rows) in matches {
            for item in rows {
                reasons
                    .entry(item.id.clone())
                    .or_insert_with(Vec::new)
                    .push((facet.clone(), weight));
                all.push(item);
            }
        }
        let mut ranked = vec![];
        for group in self.group_results(&all) {
            if !group.iter().all(|item| self.unread_interest(item)) {
                continue;
            }
            let mut why = vec![];
            let mut score = 0.;
            for item in &group {
                for (facet, weight) in &reasons[&item.id] {
                    if !why.contains(facet) {
                        why.push(facet.clone());
                        score += weight;
                    }
                }
            }
            ranked.push((
                score,
                Suggestion {
                    item: group[0].clone(),
                    reasons: why,
                },
            ));
        }
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        ranked.into_iter().map(|(_, s)| s).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{MangaId, SourceId};
    fn title(s: &str) -> SearchResult {
        SearchResult {
            id: MangaId {
                source: SourceId::new("one"),
                external_id: s.into(),
            },
            title: s.into(),
            rating: Some("8.5".into()),
            year: None,
            cover_url: None,
            kind: None,
            english_title: None,
            original_title: None,
        }
    }

    #[test]
    fn ratings_use_distinct_typed_terms_and_leave_public_scores_alone() {
        let mut lib = Library::default();
        let item = title("first");
        lib.work_mut(&item).rate(
            Some(10),
            &["Drama".into()],
            &["DRAMA".into(), "drama".into(), "Magic".into()],
        );
        lib.work_mut(&title("second"))
            .rate(Some(2), &["drama".into()], &[]);
        let p = lib.interests();
        assert_eq!((p.rated, p.average), (2, 6.));
        assert_eq!(
            (p.genres[0].count, p.genres[0].average, p.genres[0].liked),
            (2, 6., 1)
        );
        assert_eq!((p.tags.len(), p.tags[0].count), (2, 1));
        assert!(p.queries().iter().all(|(f, _)| f.kind == FacetKind::Tag));
        assert!(lib.history.is_empty());
        let w = lib.work_mut(&item);
        w.rate(Some(0), &[], &[]);
        assert_eq!(w.score(), Some(10));
        w.rate(Some(4), &[], &[]);
        assert_eq!(w.item.rating.as_deref(), Some("8.5"));
        assert!(!lib.interests().can_suggest());
        lib.work_mut(&item).rate(None, &[], &[]);
        assert_eq!(lib.interests().rated, 1);
    }

    #[test]
    fn story_tags_win_ties_but_format_still_counts() {
        let mut lib = Library::default();
        lib.work_mut(&title("first")).rate(
            Some(9),
            &[],
            &[
                "Веб".into(),
                "В цвете".into(),
                "Магия".into(),
                "ГГ имба".into(),
            ],
        );
        let p = lib.interests();
        assert_eq!(p.tags.len(), 4);
        assert_eq!(
            p.queries()
                .into_iter()
                .map(|(f, _)| f.name)
                .collect::<Vec<_>>(),
            ["ГГ имба", "Магия"]
        );
        lib.work_mut(&title("second"))
            .rate(Some(10), &[], &["Веб".into()]);
        assert_eq!(lib.interests().tags[0].name, "Веб");
    }

    #[test]
    fn recommendations_merge_reasons_and_skip_reading_translations() {
        let mut lib = Library::default();
        let reading = title("reading");
        let mut alias = title("alternate");
        alias.id.source = SourceId::new("two");
        let w = lib.work_mut(&reading);
        w.status = Status::Reading;
        w.aliases.push(alias.id.clone());
        w.rate(Some(9), &["Action".into()], &["Magic".into()]);
        let mut other = reading.clone();
        other.id.source = SourceId::new("three");
        let plan = title("plan");
        lib.work_mut(&plan).status = Status::Planned;
        let action = Facet {
            kind: FacetKind::Genre,
            name: "Action".into(),
        };
        let magic = Facet {
            kind: FacetKind::Tag,
            name: "Magic".into(),
        };
        let items = lib.rank_interests(vec![
            (
                action,
                7.,
                vec![reading, alias, other, title("single"), plan.clone()],
            ),
            (magic, 7., vec![plan.clone()]),
        ]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].item.id, plan.id);
        assert_eq!(items[0].reasons.len(), 2);
        assert_eq!(lib.interests().rated, 1);
    }

    #[test]
    fn personal_rating_survives_storage_and_can_be_enriched_later() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, mut lib) = crate::storage::Store::open(dir.path()).unwrap();
        let item = title("test");
        assert!(!lib.work_mut(&item).has_rating_record());
        lib.work_mut(&item).rate(Some(8), &[], &[]);
        store.save(lib).unwrap();
        drop(store);
        let (_, mut lib) = crate::storage::Store::open(dir.path()).unwrap();
        assert!(lib.work(&item.id).unwrap().needs_rating_terms());
        lib.work_mut(&item)
            .fill_rating_terms(&[], &["Fantasy".into()]);
        assert_eq!(lib.interests().tags[0].average, 8.);
        assert!(!lib.unread_interest(&item));
    }
}
