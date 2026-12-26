use std::sync::Arc;

use domain::{Chapter, ChapterPage, Translation};

use crate::{ports::SourceResult, registry::SourceRegistry};

pub struct GetPages {
    registry: Arc<SourceRegistry>,
}

impl GetPages {
    pub fn new(registry: Arc<SourceRegistry>) -> Self {
        Self { registry }
    }

    pub async fn execute(
        &self,
        chapter: &Chapter,
        translation: &Translation,
    ) -> SourceResult<Vec<ChapterPage>> {
        let source = self
            .registry
            .get(&chapter.manga_id.source)
            .ok_or("Manga source not registered")?;

        if !chapter
            .translations
            .iter()
            .any(|item| item.external_id == translation.external_id)
        {
            return Err("Translation does not belong to chapter".into());
        }

        source.get_pages(chapter, translation).await
    }
}
