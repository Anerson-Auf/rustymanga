use crate::{
    SourceRegistry,
    catalog::{Facet, FacetKind, Filters, Query, Sort},
    ports::{MangaSource, SourceResult},
    reader::normalized,
};
use domain::{MangaId, SearchPage, SearchResult};
use futures::future::join_all;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::time::timeout;

const REQUEST: Duration = Duration::from_secs(16);

pub struct Candidates {
    pub rows: Vec<(SearchResult, Option<i64>)>,
    pub more: bool,
    pub verify: bool,
}
impl From<SearchPage> for Candidates {
    fn from(page: SearchPage) -> Self {
        Self {
            rows: page.results.into_iter().map(|r| (r, None)).collect(),
            more: page.has_next,
            verify: false,
        }
    }
}
pub async fn terms(registry: &SourceRegistry) -> Vec<(Facet, Vec<String>)> {
    let mut all = BTreeMap::new();
    let mut sites = registry.iter().collect::<Vec<_>>();
    // Keep existing MangaLib spelling when loading a saved facet.
    sites.sort_by_key(|s| (s.id().as_str() != "mangalib", s.id().as_str().to_owned()));
    for (site, terms) in join_all(sites.into_iter().map(|s| async move {
        (
            s.id(),
            timeout(REQUEST, s.facets())
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
        )
    }))
    .await
    {
        for term in terms {
            let (_, ids) = all
                .entry((term.kind, normalized(&term.name)))
                .or_insert_with(|| (term, Vec::new()));
            if ids.last().map(String::as_str) != Some(site.as_str()) {
                ids.push(site.as_str().to_owned());
            }
        }
    }
    all.into_values().collect()
}

// Resolve the spelling used by this source, keeping genres and tags separate.
fn project(q: &Query, supported: &[Facet], flexible: bool) -> Option<(Query, Vec<String>)> {
    let mut query = q.clone();
    query.facets.clear();
    let mut skipped = vec![];
    for f in &q.facets {
        let name = normalized(&f.facet.name);
        if let Some(term) = supported
            .iter()
            .find(|t| t.kind == f.facet.kind && normalized(&t.name) == name)
        {
            query.facets.push(crate::catalog::FacetFilter {
                facet: term.clone(),
                excluded: f.excluded,
            });
        } else if flexible && !f.excluded {
            skipped.push(f.facet.name.clone());
        } else {
            return None;
        }
    }
    for (excluded, names) in [
        (false, std::mem::take(&mut query.include)),
        (true, std::mem::take(&mut query.exclude)),
    ] {
        for name in names {
            let key = normalized(&name);
            if let Some(term) = supported
                .iter()
                .filter(|t| normalized(&t.name) == key)
                .min_by_key(|t| t.kind)
            {
                let filter = crate::catalog::FacetFilter {
                    facet: term.clone(),
                    excluded,
                };
                if !query.facets.contains(&filter) {
                    query.facets.push(filter)
                }
            } else if flexible && !excluded {
                skipped.push(name);
            } else {
                return None;
            }
        }
    }
    if !skipped.is_empty() && query.facets.iter().all(|f| f.excluded) {
        return None;
    }
    query.any_genre = flexible;
    Some((query, skipped))
}

pub fn matches_terms(q: &Query, mut present: impl FnMut(&Facet) -> bool) -> bool {
    let mut any = None;
    for f in &q.facets {
        let found = present(&f.facet);
        if q.any_genre && f.facet.kind == FacetKind::Genre && !f.excluded {
            any = Some(any.unwrap_or(false) || found);
        } else if f.excluded == found {
            return false;
        }
    }
    any.unwrap_or(true)
}
pub fn matches_title(q: &Query, item: &SearchResult) -> bool {
    q.title.is_empty()
        || [
            Some(&item.title),
            item.english_title.as_ref(),
            item.original_title.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|name| normalized(name).contains(&normalized(&q.title)))
}

#[derive(Default)]
pub struct Batch {
    pub results: Vec<SearchResult>,
    pub skipped: HashMap<String, Vec<String>>,
    pub failed: Vec<String>,
    pub more: bool,
}

struct Lane {
    source: Arc<dyn MangaSource>,
    query: Query,
    planned: bool,
    skipped: Vec<String>,
    page: u32,
    more: bool,
    verify: bool,
    queue: VecDeque<(SearchResult, Option<i64>)>,
    failed: bool,
    emitted: usize,
}

impl Lane {
    async fn fill(
        &mut self,
        filters: &Filters,
        flexible: bool,
        budget: &mut usize,
    ) -> SourceResult<()> {
        if !self.planned {
            if !self.query.facets.is_empty()
                || !self.query.include.is_empty()
                || !self.query.exclude.is_empty()
            {
                let terms = self.source.facets().await?;
                let Some((q, skipped)) = project(&self.query, &terms, flexible) else {
                    self.more = false;
                    return Ok(());
                };
                self.query = q;
                self.skipped = skipped;
            }
            self.planned = true;
        }
        let dated = filters.sort == Sort::Updated;
        loop {
            if let Some((row, stamp)) = self.queue.front_mut() {
                if stamp.is_some() {
                    break;
                }
                if !dated && !self.verify {
                    *stamp = Some(0);
                    break;
                }
                if *budget == 0 {
                    break;
                }
                *budget -= 1;
                *stamp = self
                    .source
                    .resolve(&row.id.external_id, &self.query, dated)
                    .await?;
                if stamp.is_some() {
                    break;
                }
                self.queue.pop_front();
            } else {
                if !self.more || *budget == 0 {
                    break;
                }
                *budget -= 1;
                let batch = self
                    .source
                    .candidates(&self.query, filters, self.page)
                    .await?;
                self.page += 1;
                self.more = batch.more;
                self.verify = batch.verify;
                self.queue.extend(
                    batch
                        .rows
                        .into_iter()
                        .filter(|(r, _)| filters.allows(r.kind.as_ref())),
                );
            }
        }
        Ok(())
    }
    fn active(&self) -> bool {
        self.more || !self.queue.is_empty()
    }
}

pub struct Feed {
    lanes: Vec<Lane>,
    filters: Filters,
    flexible: bool,
    seen: HashSet<MangaId>,
}

impl Feed {
    pub fn new(registry: &SourceRegistry, query: Query, filters: Filters, flexible: bool) -> Self {
        let mut lanes = registry
            .iter()
            .filter(|s| s.supports_updates())
            .map(|s| Lane {
                source: s.clone(),
                query: query.clone(),
                planned: false,
                skipped: vec![],
                page: 1,
                more: true,
                verify: false,
                queue: VecDeque::new(),
                failed: false,
                emitted: 0,
            })
            .collect::<Vec<_>>();
        lanes.sort_by_key(|l| l.source.id().as_str().to_owned());
        Self {
            lanes,
            filters,
            flexible,
            seen: HashSet::new(),
        }
    }

    /// Keep a head from each source across calls. Only advance the source that won.
    pub async fn next(&mut self, limit: usize) -> Batch {
        let mut batch = Batch::default();
        let mut budgets = vec![limit.clamp(1, 30) + 2; self.lanes.len()];
        let dated = self.filters.sort == Sort::Updated;
        let filters = &self.filters;
        let flexible = self.flexible;
        while batch.results.len() < limit {
            join_all(
                self.lanes
                    .iter_mut()
                    .zip(&mut budgets)
                    .filter(|(l, _)| l.active())
                    .map(|(lane, budget)| async move {
                        if !matches!(
                            timeout(REQUEST, lane.fill(filters, flexible, budget)).await,
                            Ok(Ok(()))
                        ) {
                            lane.failed = true;
                            lane.more = false;
                            lane.queue.clear();
                        }
                    }),
            )
            .await;
            // Do not advance past an unresolved head even on a sparse page.
            if dated
                && self
                    .lanes
                    .iter()
                    .any(|l| l.active() && l.queue.front().is_none_or(|r| r.1.is_none()))
            {
                break;
            }
            let Some(lane) = self
                .lanes
                .iter_mut()
                .filter(|l| l.queue.front().is_some_and(|r| r.1.is_some()))
                .max_by_key(|l| {
                    (
                        if dated { l.queue[0].1 } else { None },
                        std::cmp::Reverse(l.emitted),
                    )
                })
            else {
                break;
            };
            let (item, _) = lane.queue.pop_front().unwrap();
            lane.emitted += 1;
            if self.seen.insert(item.id.clone()) {
                batch.results.push(item)
            }
        }
        for lane in &self.lanes {
            let id = lane.source.id().as_str().to_owned();
            if !lane.skipped.is_empty() {
                batch.skipped.insert(id.clone(), lane.skipped.clone());
            }
            if lane.failed {
                batch.failed.push(id);
            }
            batch.more |= lane.active();
        }
        batch
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
