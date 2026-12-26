use std::sync::Arc;

use domain::{SearchPage, SourceId};
use futures::{StreamExt, stream::FuturesUnordered};

use crate::{ports::SourceResult, registry::SourceRegistry};

#[derive(Debug)]
pub struct SourceSearchResult {
    pub source_id: SourceId,
    pub result: SourceResult<SearchPage>,
}

#[derive(Debug)]
pub struct SearchReport {
    pub sources: Vec<SourceSearchResult>,
}

pub struct SearchManga {
    registry: Arc<SourceRegistry>,
}

pub use crate::catalog::Query;
use crate::catalog::{Filters, Sort};
impl Query {
    pub fn supported(&self, source: &dyn crate::ports::MangaSource, filters: &Filters) -> bool {
        if let Some((id, _)) = &self.credit {
            return *id == source.id() && source.advanced_search();
        }
        self.plain_title()
            || source.advanced_search()
            || (filters.sort == Sort::Popular
                && self.exclude.is_empty()
                && self.title.is_empty()
                && self
                    .facets
                    .iter()
                    .all(|f| !f.excluded && f.facet.kind == crate::catalog::FacetKind::Genre)
                && source.supports_catalog(self.include.len() + self.facets.len()))
    }
    pub async fn fetch(
        &self,
        source: &dyn crate::ports::MangaSource,
        filters: &Filters,
        page: u32,
    ) -> SourceResult<SearchPage> {
        if page == 0 || !self.supported(source, filters) {
            return Err("Этот фильтр недоступен".into());
        }
        let mut found = tokio::time::timeout(
            std::time::Duration::from_secs(16),
            source.filtered(self, filters, page),
        )
        .await??;
        found
            .results
            .retain(|item| filters.allows(item.kind.as_ref()));
        Ok(found)
    }
}
impl SearchManga {
    pub fn new(registry: Arc<SourceRegistry>) -> Self {
        Self { registry }
    }

    pub async fn execute(&self, query: &str, page: u32) -> SourceResult<SearchReport> {
        let query = query.trim();

        if query.is_empty() {
            return Err("Search query cannot be empty".into());
        }

        if page == 0 {
            return Err("Page must be greater than zero".into());
        }

        let mut pending = FuturesUnordered::new();

        for source in self.registry.iter() {
            pending.push(async move {
                SourceSearchResult {
                    source_id: source.id(),
                    result: source.search(query, page).await,
                }
            });
        }

        let mut sources = Vec::with_capacity(self.registry.len());

        while let Some(result) = pending.next().await {
            sources.push(result);
        }

        Ok(SearchReport { sources })
    }
}

impl SearchReport {
    pub fn total_results(&self) -> usize {
        self.sources
            .iter()
            .filter_map(|source| source.result.as_ref().ok())
            .map(|page| page.results.len())
            .sum()
    }

    pub fn successful_sources(&self) -> usize {
        self.sources
            .iter()
            .filter(|source| source.result.is_ok())
            .count()
    }

    pub fn failed_sources(&self) -> usize {
        self.sources
            .iter()
            .filter(|source| source.result.is_err())
            .count()
    }

    pub fn has_results(&self) -> bool {
        self.total_results() > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    use crate::ports::MangaSource;

    use domain::{Chapter, ChapterPage, MangaInfo, Translation};

    struct MockSource {
        id: &'static str,
        should_fail: bool,
    }

    #[async_trait]
    impl MangaSource for MockSource {
        fn id(&self) -> SourceId {
            SourceId::new(self.id)
        }

        async fn search(&self, _query: &str, page: u32) -> SourceResult<SearchPage> {
            if self.should_fail {
                return Err("Mock network error".into());
            }

            Ok(SearchPage {
                results: Vec::new(),
                page,
                has_next: false,
            })
        }

        async fn get_info(&self, _slug: &str) -> SourceResult<MangaInfo> {
            unimplemented!()
        }

        async fn get_chapters(&self, _slug: &str) -> SourceResult<Vec<Chapter>> {
            unimplemented!()
        }

        async fn get_pages(
            &self,
            _chapter: &Chapter,
            _translation: &Translation,
        ) -> SourceResult<Vec<ChapterPage>> {
            unimplemented!()
        }
    }

    fn create_use_case(sources: &[(&'static str, bool)]) -> SearchManga {
        let mut registry = SourceRegistry::new();

        for &(id, should_fail) in sources {
            registry.register(MockSource { id, should_fail });
        }

        SearchManga::new(Arc::new(registry))
    }

    #[tokio::test]
    async fn title_search_survives_unsupported_sort_but_keeps_filters() {
        let site = MockSource {
            id: "basic",
            should_fail: false,
        };
        for sort in [Sort::Popular, Sort::Updated, Sort::Newest, Sort::Rating] {
            let filters = Filters {
                sort,
                ..Default::default()
            };
            assert!(
                Query::parse("Лаки Мия")
                    .fetch(&site, &filters, 1)
                    .await
                    .is_ok()
            );
            assert!(!Query::parse("Лаки Мия #-Ужасы").supported(&site, &filters));
        }
    }
    #[tokio::test]
    async fn all_sources_success() {
        let search = create_use_case(&[("source_a", false), ("source_b", false)]);

        let report = search.execute("manga", 1).await.unwrap();

        assert_eq!(report.sources.len(), 2);
        assert_eq!(report.successful_sources(), 2);
        assert_eq!(report.failed_sources(), 0);
    }

    #[tokio::test]
    async fn partial_failure() {
        let search = create_use_case(&[("source_a", false), ("source_b", true)]);

        let report = search.execute("manga", 1).await.unwrap();

        assert_eq!(report.successful_sources(), 1);
        assert_eq!(report.failed_sources(), 1);
    }

    #[tokio::test]
    async fn all_sources_failed() {
        let search = create_use_case(&[("source_a", true), ("source_b", true)]);

        let report = search.execute("manga", 1).await.unwrap();

        assert_eq!(report.successful_sources(), 0);
        assert_eq!(report.failed_sources(), 2);
    }

    #[tokio::test]
    async fn empty_registry() {
        let search = create_use_case(&[]);

        let report = search.execute("manga", 1).await.unwrap();

        assert!(report.sources.is_empty());
        assert_eq!(report.total_results(), 0);
    }

    #[tokio::test]
    async fn empty_query() {
        let search = create_use_case(&[]);

        assert!(search.execute("", 1).await.is_err());
    }

    #[tokio::test]
    async fn whitespace_query() {
        let search = create_use_case(&[]);

        assert!(search.execute("   ", 1).await.is_err());
    }

    #[tokio::test]
    async fn invalid_page() {
        let search = create_use_case(&[]);

        assert!(search.execute("manga", 0).await.is_err());
    }
}
