use async_trait::async_trait;
use domain::{Chapter, ChapterPage, MangaInfo, SearchPage, SourceId, Translation};
use std::error::Error;

pub type SourceError = Box<dyn Error + Send + Sync>;
pub type SourceResult<T> = Result<T, SourceError>;

#[async_trait]
pub trait MangaSource: Send + Sync {
    fn id(&self) -> SourceId;

    async fn get_info(&self, slug: &str) -> SourceResult<MangaInfo>;

    /// Optional original-script titles for verifying a potential catalogue duplicate.
    async fn original_names(&self, _slug: &str) -> SourceResult<Vec<String>> {
        Ok(vec![])
    }

    async fn get_chapters(&self, slug: &str) -> SourceResult<Vec<Chapter>>;

    async fn get_pages(
        &self,
        chapter: &Chapter,
        translation: &Translation,
    ) -> SourceResult<Vec<ChapterPage>>;

    fn supports_catalog(&self, _tag_count: usize) -> bool {
        false
    }
    async fn catalog(&self, _tags: &[String], _page: u32) -> SourceResult<SearchPage> {
        Err("Нет каталога по тегам".into())
    }
    fn supports_updates(&self) -> bool {
        false
    }
    async fn candidates(
        &self,
        query: &crate::catalog::Query,
        filters: &crate::catalog::Filters,
        page: u32,
    ) -> SourceResult<crate::timeline::Candidates> {
        Ok(self.filtered(query, filters, page).await?.into())
    }
    /// Resolve only the front of a sorted stream if its catalogue omits timestamps.
    async fn resolve(
        &self,
        _slug: &str,
        _query: &crate::catalog::Query,
        _dated: bool,
    ) -> SourceResult<Option<i64>> {
        Err("Missing update timestamp".into())
    }
    fn advanced_search(&self) -> bool {
        false
    }
    async fn facets(&self) -> SourceResult<Vec<crate::catalog::Facet>> {
        Ok(vec![])
    }
    async fn tags(&self) -> SourceResult<Vec<String>> {
        Ok(vec![])
    }
    async fn filtered(
        &self,
        q: &crate::catalog::Query,
        _filters: &crate::catalog::Filters,
        page: u32,
    ) -> SourceResult<SearchPage> {
        if q.plain_title() {
            self.search(&q.title, page).await
        } else {
            let mut genres = q.include.clone();
            for f in &q.facets {
                if f.excluded || f.facet.kind != crate::catalog::FacetKind::Genre {
                    return Err("Источник не поддерживает этот фильтр".into());
                }
                genres.push(f.facet.name.clone());
            }
            self.catalog(&genres, page).await
        }
    }
    fn referer(&self) -> &'static str {
        ""
    }
    async fn search(&self, query: &str, page: u32) -> SourceResult<SearchPage>;
}
