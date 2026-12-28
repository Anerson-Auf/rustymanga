use super::*;
use crate::{
    SourceRegistry,
    catalog::{Filters, Query, Sort},
    timeline::Feed,
};

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedSearch {
    pub id: String,
    pub name: String,
    pub query: Query,
    pub filters: Filters,
    pub flexible: bool,
    pub hide_dismissed: bool,
    pub watch: bool,
    pub unseen: usize,
    // A successful empty response is a baseline. A failed request is not.
    checked: HashSet<String>,
    recent: Vec<MangaId>,
}

impl SavedSearch {
    pub fn new(
        name: String,
        query: Query,
        filters: Filters,
        flexible: bool,
        hide_dismissed: bool,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            query,
            filters,
            flexible,
            hide_dismissed,
            watch: false,
            unseen: 0,
            checked: Default::default(),
            recent: vec![],
        }
    }
    pub fn toggle(&mut self) {
        self.watch = !self.watch;
        self.unseen = 0;
        self.checked.clear();
        self.recent.clear();
    }

    pub async fn check(&self, registry: &SourceRegistry) -> (Vec<SearchResult>, HashSet<String>) {
        let mut rows = Vec::new();
        let mut sites = HashSet::new();
        if self.query.credit.is_none()
            && (self.filters.sort == Sort::Updated || !self.query.facets.is_empty())
        {
            let mut feed = Feed::new(
                registry,
                self.query.clone(),
                self.filters.clone(),
                self.flexible,
            );
            sites.extend(
                registry
                    .iter()
                    .filter(|s| s.supports_updates())
                    .map(|s| s.id().as_str().to_owned()),
            );
            for _ in 0..3 {
                let page = feed.next(24).await;
                rows.extend(page.results);
                for failed in page.failed {
                    sites.remove(&failed);
                }
                if !page.more || rows.len() >= 24 {
                    break;
                }
            }
        } else {
            let sources = registry
                .iter()
                .filter(|s| self.query.supported(s.as_ref(), &self.filters))
                .cloned()
                .collect::<Vec<_>>();
            for pair in sources.chunks(2) {
                let pages = futures::future::join_all(
                    pair.iter()
                        .map(|s| self.query.fetch(s.as_ref(), &self.filters, 1)),
                )
                .await;
                for (site, result) in pair.iter().zip(pages) {
                    if let Ok(page) = result {
                        sites.insert(site.id().as_str().to_owned());
                        rows.extend(page.results);
                    }
                }
            }
        }
        rows.retain(|r| self.filters.allows(r.kind.as_ref()));
        (rows, sites)
    }

    fn observe(&mut self, groups: Vec<Vec<MangaId>>, sites: HashSet<String>) -> usize {
        if !self.watch {
            return 0;
        }
        let mut known = self.recent.iter().collect::<HashSet<_>>();
        let mut added = 0;
        for group in &groups {
            if group
                .iter()
                .any(|id| self.checked.contains(id.source.as_str()))
                && !group.iter().any(|id| known.contains(id))
            {
                added += 1
            }
            known.extend(group);
        }
        self.checked.extend(sites);
        let mut unique = HashSet::new();
        self.recent = groups
            .into_iter()
            .flatten()
            .chain(self.recent.drain(..))
            .filter(|id| unique.insert(id.clone()))
            .take(512)
            .collect();
        self.unseen = self.unseen.saturating_add(added);
        added
    }
}

impl Library {
    pub fn observe_search(
        &mut self,
        id: &str,
        rows: Vec<SearchResult>,
        sites: HashSet<String>,
    ) -> usize {
        let Some(i) = self
            .collection
            .searches
            .iter()
            .position(|q| q.id == id && q.watch)
        else {
            return 0;
        };
        let hide = self.collection.searches[i].hide_dismissed;
        let groups = self
            .group_catalog(&rows, &Default::default())
            .into_iter()
            .filter(|g| !hide || !g.iter().any(|r| self.dismissed(r)))
            .map(|g| g.into_iter().map(|r| r.id.clone()).collect())
            .collect();
        self.collection.searches[i].observe(groups, sites)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Facet, FacetKind};
    #[test]
    fn search_baselines_are_per_site_and_reordering_is_quiet() {
        let mut query = Query::default();
        Facet {
            kind: FacetKind::Genre,
            name: "Боевик".into(),
        }
        .cycle(&mut query.facets);
        let tag = Facet {
            kind: FacetKind::Tag,
            name: "ГГ имба".into(),
        };
        tag.cycle(&mut query.facets);
        tag.cycle(&mut query.facets);
        let mut q = SavedSearch::new(
            "one".into(),
            query.clone(),
            Filters {
                sort: Sort::Updated,
                hidden: vec!["Маньхуа".into()],
            },
            true,
            false,
        );
        q.toggle();
        let id = |s: &str, n: &str| MangaId {
            source: domain::SourceId::new(s),
            external_id: n.into(),
        };
        let a = id("a", "1");
        let b = id("b", "2");
        assert_eq!(q.observe(vec![], HashSet::from(["a".into()])), 0);
        let mut q: SavedSearch = serde_json::from_slice(&serde_json::to_vec(&q).unwrap()).unwrap();
        assert_eq!(q.query, query);
        assert!(q.flexible && q.filters.sort == Sort::Updated);
        assert_eq!(
            q.observe(
                vec![vec![a.clone()], vec![b.clone()]],
                HashSet::from(["b".into()])
            ),
            1
        );
        assert_eq!(
            q.observe(vec![vec![b], vec![a, id("b", "3")]], HashSet::new()),
            0
        );
        assert_eq!(q.unseen, 1);
        q.toggle();
        assert_eq!(q.unseen, 0);
    }
}
