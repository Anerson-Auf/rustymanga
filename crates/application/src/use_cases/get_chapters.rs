use std::sync::Arc;

use domain::{Chapter, MangaId};

use crate::{ports::SourceResult, registry::SourceRegistry};

pub struct GetChapters {
    registry: Arc<SourceRegistry>,
}

impl GetChapters {
    pub fn new(registry: Arc<SourceRegistry>) -> Self {
        Self { registry }
    }

    pub async fn execute(&self, manga_id: &MangaId) -> SourceResult<Vec<Chapter>> {
        let source = self
            .registry
            .get(&manga_id.source)
            .ok_or("Manga source not registered")?;

        source.get_chapters(&manga_id.external_id).await
    }
}
