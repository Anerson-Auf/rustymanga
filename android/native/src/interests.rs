use super::library::Shelf;
use super::*;
use application::library::interests::Affinity;

#[derive(uniffi::Record)]
pub struct InterestStat {
    pub name: String,
    pub count: i32,
    pub average: f32,
    pub liked: i32,
}

impl From<Affinity> for InterestStat {
    fn from(value: Affinity) -> Self {
        Self {
            name: value.name,
            count: value.count as i32,
            average: value.average,
            liked: value.liked as i32,
        }
    }
}

#[derive(uniffi::Record)]
pub struct InterestProfile {
    pub can_suggest: bool,
    pub rated: i32,
    pub average: f32,
    pub genres: Vec<InterestStat>,
    pub tags: Vec<InterestStat>,
}

#[derive(uniffi::Record)]
pub struct Recommendation {
    pub title: Title,
    pub reasons: Vec<CatalogTerm>,
}

#[derive(uniffi::Record)]
pub struct Recommendations {
    pub items: Vec<Recommendation>,
    pub failed: bool,
}

#[uniffi::export(async_runtime = "tokio")]
impl Mobile {
    pub fn rate(
        &self,
        title: Title,
        score: Option<i32>,
        genres: Vec<String>,
        tags: Vec<String>,
    ) -> Result<Shelf, Failure> {
        if score.is_some_and(|s| !(1..=10).contains(&s)) {
            return Err(Failure::Unavailable);
        }
        self.change(|lib| {
            lib.work_mut(&title.item())
                .rate(score.map(|s| s as u8), &genres, &tags);
        })
    }

    pub fn migrate_stars(
        &self,
        stars: std::collections::HashMap<String, i32>,
    ) -> Result<Shelf, Failure> {
        self.change(|lib| {
            for w in &mut lib.collection.works {
                if w.has_rating_record() {
                    continue;
                }
                let old = w.ids().find_map(|id| {
                    stars
                        .get(&format!("{}:{}", id.source.as_str(), id.external_id))
                        .copied()
                        .filter(|s| (1..=5).contains(s))
                });
                if let Some(value) = old {
                    Arc::make_mut(w).rate(Some(value as u8 * 2), &[], &[]);
                }
            }
        })
    }

    pub fn fill_rating_terms(
        &self,
        title: Title,
        genres: Vec<String>,
        tags: Vec<String>,
    ) -> Result<Shelf, Failure> {
        self.change(|lib| {
            let item = title.item();
            if lib.work(&item.id).is_some_and(|w| w.needs_rating_terms()) {
                lib.work_mut(&item).fill_rating_terms(&genres, &tags);
            }
        })
    }

    pub fn interests(&self) -> Result<InterestProfile, Failure> {
        let data = self
            .library
            .lock()
            .map_err(|_| Failure::Storage)?
            .1
            .interests();
        Ok(InterestProfile {
            can_suggest: data.can_suggest(),
            rated: data.rated as i32,
            average: data.average,
            genres: data.genres.into_iter().map(Into::into).collect(),
            tags: data.tags.into_iter().map(Into::into).collect(),
        })
    }

    pub fn unread_interests(&self, titles: Vec<Title>) -> Result<Vec<bool>, Failure> {
        let state = self.library.lock().map_err(|_| Failure::Storage)?;
        Ok(titles
            .iter()
            .map(|title| state.1.unread_interest(&title.item()))
            .collect())
    }

    pub async fn recommendations(&self) -> Result<Recommendations, Failure> {
        let lib = self.library.lock().map_err(|_| Failure::Storage)?.1.clone();
        let batch = lib.interest_candidates(&self.registry).await;
        let items = batch
            .items
            .into_iter()
            .map(|suggestion| Recommendation {
                title: Title::from_item(suggestion.item, &self.registry),
                reasons: suggestion
                    .reasons
                    .into_iter()
                    .map(|term| CatalogTerm {
                        name: term.name,
                        tag: term.kind == FacetKind::Tag,
                    })
                    .collect(),
            })
            .collect();
        Ok(Recommendations {
            items,
            failed: batch.failed,
        })
    }
}
