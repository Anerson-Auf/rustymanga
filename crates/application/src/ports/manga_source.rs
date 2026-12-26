use async_trait::async_trait;
use domain::{Chapter, ChapterPage, MangaInfo, SearchPage, SourceId, Translation};
use std::error::Error;

pub type SourceError = Box<dyn Error + Send + Sync>;
pub type SourceResult<T> = Result<T, SourceError>;

#[async_trait]
pub trait MangaSource: Send + Sync {
    fn id(&self) -> SourceId;

    async fn get_info(&self, slug: &str) -> SourceResult<MangaInfo>;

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
    fn advanced_search(&self) -> bool {
        false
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
            self.catalog(&q.include, page).await
        }
    }
    fn referer(&self) -> &'static str {
        ""
    }
    async fn search(&self, query: &str, page: u32) -> SourceResult<SearchPage>;
}
