use super::*;
use application::catalog::EditionIndex;
use std::collections::{HashMap, HashSet};

#[derive(Default, uniffi::Object)]
pub struct CatalogEditions {
    index: tokio::sync::Mutex<EditionIndex>,
}

#[uniffi::export]
impl CatalogEditions {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
}

#[derive(uniffi::Record)]
pub struct EditionGroup {
    pub positions: Vec<i32>,
    pub allow_alias: bool,
}

#[uniffi::export(async_runtime = "tokio")]
impl Mobile {
    pub async fn catalog_groups(
        &self,
        editions: Arc<CatalogEditions>,
        titles: Vec<Title>,
    ) -> Result<Vec<EditionGroup>, Failure> {
        let rows: Vec<_> = titles.iter().map(Title::item).collect();
        let mut index = editions.index.lock().await;
        index.verify(&self.registry, &rows).await;
        let mut positions = HashMap::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            positions.entry(&row.id).or_insert(i as i32);
        }
        let lib = self.library.lock().map_err(|_| Failure::Storage)?.1.clone();
        let owned: HashSet<_> = lib.collection.works.iter().flat_map(|w| w.ids()).collect();
        Ok(lib
            .group_catalog(&rows, &index)
            .into_iter()
            .map(|group| {
                let first = &group[0].id;
                let mut ordered: Vec<_> = group.iter().map(|row| positions[&row.id]).collect();
                ordered.sort_unstable();
                EditionGroup {
                    allow_alias: group.len() == 1
                        && index.original(first).is_none()
                        && !owned.contains(first),
                    positions: ordered,
                }
            })
            .collect())
    }
}
