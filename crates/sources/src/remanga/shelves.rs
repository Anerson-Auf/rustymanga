use super::{ReMangaSource, dto::ReMangaSearchItem};
use application::ports::SourceResult;
use domain::SearchResult;
use serde::Deserialize;

#[derive(Clone)]
pub struct Shelf {
    pub id: u64,
    pub name: String,
    pub titles: Vec<SearchResult>,
}

#[derive(Deserialize)]
struct Collection {
    id: u64,
    name: String,
    titles: Vec<ReMangaSearchItem>,
}
impl From<Collection> for Shelf {
    fn from(c: Collection) -> Self {
        Self {
            id: c.id,
            name: c.name,
            titles: c.titles.into_iter().map(Into::into).collect(),
        }
    }
}
impl ReMangaSource {
    pub async fn shelf(&self, id: u64) -> SourceResult<Shelf> {
        #[derive(Deserialize)]
        struct Item {
            title: ReMangaSearchItem,
        }
        #[derive(Deserialize)]
        struct Slider {
            name: String,
            titles: Vec<Item>,
        }
        let data: Slider = self
            .get(format!("https://api.remanga.org/api/v2/titles/sliders/{id}/").parse()?)
            .await?;
        Ok(Shelf {
            id,
            name: data.name,
            titles: data.titles.into_iter().map(|x| x.title.into()).collect(),
        })
    }
    pub async fn collections(&self, page: u32) -> SourceResult<(Vec<Shelf>, bool)> {
        #[derive(Deserialize)]
        struct Page {
            results: Vec<Collection>,
            next: Option<u32>,
        }
        let data: Page = self
            .get(
                format!("https://api.remanga.org/api/v2/titles/collections/?page={page}")
                    .parse()?,
            )
            .await?;
        Ok((
            data.results.into_iter().map(Into::into).collect(),
            data.next.is_some(),
        ))
    }
    pub async fn collection(&self, id: u64) -> SourceResult<Shelf> {
        Ok(self
            .get::<Collection>(
                format!("https://api.remanga.org/api/v2/titles/collections/{id}/").parse()?,
            )
            .await?
            .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::{
        catalog::{Filters, Query, Sort},
        ports::MangaSource,
    };
    #[tokio::test]
    #[ignore = "public network"]
    async fn live_catalogs() {
        let r = ReMangaSource::new().unwrap();
        for id in [20, 35, 22, 26] {
            assert!(!r.shelf(id).await.unwrap().titles.is_empty());
        }
        let (items, _) = r.collections(1).await.unwrap();
        assert!(r.collection(items[0].id).await.unwrap().titles.len() >= items[0].titles.len());
        for site in [
            crate::mangalib::MangaLibSource::new().unwrap(),
            crate::mangalib::MangaLibSource::slashlib().unwrap(),
        ] {
            assert!(site.tags().await.unwrap().len() > 100);
            let f = Filters {
                sort: Sort::Updated,
                hidden: vec!["Маньхуа".into()],
            };
            let results = Query::parse("#Романтика #-Ужасы")
                .fetch(&site, &f, 1)
                .await
                .unwrap()
                .results;
            assert!(!results.is_empty());
            assert!(
                results
                    .iter()
                    .all(|x| x.id.source == site.id() && f.allows(x.kind.as_ref()))
            );
        }
    }
}
