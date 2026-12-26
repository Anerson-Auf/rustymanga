use std::{collections::HashMap, sync::Arc};

use domain::SourceId;

use crate::ports::MangaSource;

#[derive(Default)]
pub struct SourceRegistry {
    sources: HashMap<SourceId, Arc<dyn MangaSource>>,
}

impl SourceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, source: impl MangaSource + 'static) -> Option<Arc<dyn MangaSource>> {
        self.sources.insert(source.id(), Arc::new(source))
    }

    pub fn get(&self, id: &SourceId) -> Option<Arc<dyn MangaSource>> {
        self.sources.get(id).cloned()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn MangaSource>> {
        self.sources.values()
    }

    pub fn len(&self) -> usize {
        self.sources.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }
}
