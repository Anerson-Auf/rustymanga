use std::sync::Arc;

use domain::{MangaId, MangaInfo};

use crate::{ports::SourceResult, registry::SourceRegistry};

pub struct GetMangaInfo {
    registry: Arc<SourceRegistry>,
}

impl GetMangaInfo {
    pub fn new(registry: Arc<SourceRegistry>) -> Self {
        Self { registry }
    }

    pub async fn execute(&self, manga_id: &MangaId) -> SourceResult<MangaInfo> {
        let source = self
            .registry
            .get(&manga_id.source)
            .ok_or("Manga source not registered")?;

        source.get_info(&manga_id.external_id).await
    }
}
