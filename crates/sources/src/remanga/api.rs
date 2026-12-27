use super::dto::{ReMangaNamedEntity, ReMangaSearchItem};
use application::{
    catalog::{Facet, FacetKind, Filters, Query, Sort},
    timeline::{Candidates, matches_terms, matches_title},
};
use std::{collections::HashSet, error::Error, time::Duration};

use application::ports::{MangaSource, SourceResult};
use async_trait::async_trait;
use domain::{Chapter, MangaId, MangaInfo, SearchPage, SourceId};
use futures::{StreamExt, stream};

use super::dto::{PageLink, ReMangaChapter, ReMangaPage, ReMangaTitle};
use crate::remanga::dto::{ReMangaChapterContent, ReMangaSearchResponse};
use domain::{ChapterPage, Translation};
use reqwest::{
    Client, Url,
    header::{ACCEPT, REFERER},
};
use serde::de::DeserializeOwned;

const BASE_URL: &str = "https://api.remanga.org/";
const SEARCH_ENDPOINT: &str = "api/v2/search/";
const TITLE_ENDPOINT: &str = "api/v3/titles/";
const CHAPTERS_ENDPOINT: &str = "api/v2/titles/chapters/";

const PAGE_SIZE: u32 = 40;

pub struct ReMangaSource {
    client: Client,
    terms: tokio::sync::OnceCell<Vec<(Facet, u64)>>,
}

impl ReMangaSource {
    pub const SOURCE_ID: &'static str = "remanga";
    pub fn new() -> Result<Self, reqwest::Error> {
        Self::routed(None)
    }
    pub fn routed(proxy: Option<&str>) -> Result<Self, reqwest::Error> {
        Self::from_builder(crate::network::client(proxy)?)
    }

    /// Dedicated HTTPS client for platforms whose trust store lacks the API's CA.
    pub fn with_api_root(pem: &[u8]) -> Result<Self, reqwest::Error> {
        Self::from_builder(
            Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .tls_certs_only([reqwest::Certificate::from_pem(pem)?]),
        )
    }

    fn from_builder(builder: reqwest::ClientBuilder) -> Result<Self, reqwest::Error> {
        let client = builder
            .timeout(Duration::from_secs(15))
            .user_agent("MangaReader/0.1")
            .build()?;

        Ok(Self {
            client,
            terms: Default::default(),
        })
    }

    pub(super) async fn get<T>(&self, url: Url) -> Result<T, Box<dyn Error + Send + Sync>>
    where
        T: DeserializeOwned,
    {
        Ok(crate::network::send(
            "remanga",
            self.client
                .get(url)
                .header(ACCEPT, "application/json")
                .header(REFERER, "https://remanga.org/"),
        )
        .await?
        .error_for_status()?
        .json::<T>()
        .await?)
    }

    async fn terms(&self) -> SourceResult<&Vec<(Facet, u64)>> {
        self.terms
            .get_or_try_init(|| async {
                let base = Url::parse(BASE_URL)?;
                let (genres, tags) = tokio::try_join!(
                    self.get::<Vec<ReMangaNamedEntity>>(base.join("api/v2/titles/genres/")?),
                    self.get::<Vec<ReMangaNamedEntity>>(base.join("api/v2/titles/categories/")?)
                )?;
                Ok([(FacetKind::Genre, genres), (FacetKind::Tag, tags)]
                    .into_iter()
                    .flat_map(|(kind, list)| {
                        list.into_iter()
                            .filter(|t| {
                                !t.name.trim().is_empty() && !t.name.eq_ignore_ascii_case("test")
                            })
                            .map(move |t| (Facet { kind, name: t.name }, t.id))
                    })
                    .collect())
            })
            .await
    }
    pub async fn get_title(
        &self,
        slug: &str,
    ) -> Result<ReMangaTitle, Box<dyn Error + Send + Sync>> {
        let mut url = Url::parse(BASE_URL)?.join(TITLE_ENDPOINT)?;

        url.path_segments_mut()
            .map_err(|_| "Invalid title URL")?
            .pop_if_empty()
            .push(slug)
            .push("");

        self.get(url).await
    }

    pub async fn get_chapters_page(
        &self,
        branch_id: u64,
        page: u32,
    ) -> Result<ReMangaPage<ReMangaChapter>, Box<dyn Error + Send + Sync>> {
        self.get(Self::chapters_url(branch_id, page)?).await
    }

    fn chapters_url(branch_id: u64, page: u32) -> SourceResult<Url> {
        let mut url = Url::parse(BASE_URL)?.join(CHAPTERS_ENDPOINT)?;
        url.query_pairs_mut()
            .append_pair("branch_id", &branch_id.to_string())
            .append_pair("page", &page.to_string())
            .append_pair("count", &PAGE_SIZE.to_string())
            .append_pair("ordering", "-index");

        Ok(url)
    }

    pub async fn get_chapters(
        &self,
        branch_id: u64,
    ) -> Result<Vec<ReMangaChapter>, Box<dyn Error + Send + Sync>> {
        let mut chapters = Vec::new();

        let mut seen_chapters = HashSet::new();
        let mut visited_pages = HashSet::from([Self::chapters_url(branch_id, 1)?]);

        let base = Url::parse(BASE_URL)?;
        let mut page = self.get_chapters_page(branch_id, 1).await?;

        loop {
            chapters.extend(
                page.results
                    .into_iter()
                    .filter(|chapter| seen_chapters.insert(chapter.id)),
            );

            let Some(next) = page.next else {
                break;
            };

            let url = match next {
                PageLink::Number(n) => Self::chapters_url(branch_id, n)?,
                PageLink::Url(link) => match link.parse::<u32>() {
                    Ok(n) => Self::chapters_url(branch_id, n)?,
                    Err(_) => base.join(&link)?,
                },
            };

            if url.origin() != base.origin() {
                return Err("Unexpected pagination origin".into());
            }

            if !visited_pages.insert(url.clone()) {
                return Err("ReManga pagination loop detected".into());
            }

            page = self.get(url).await?;
        }

        Ok(chapters)
    }
    pub async fn fetch_chapter_content(
        &self,
        chapter_id: u64,
    ) -> SourceResult<ReMangaChapterContent> {
        let url = Url::parse(BASE_URL)?.join(&format!("api/v2/titles/chapters/{chapter_id}/"))?;

        self.get(url).await
    }
    pub async fn fetch_search(
        &self,
        query: &str,
        page: u32,
    ) -> SourceResult<ReMangaSearchResponse> {
        let mut url = Url::parse(BASE_URL)?.join(SEARCH_ENDPOINT)?;

        url.query_pairs_mut()
            .append_pair("query", query)
            .append_pair("page", &page.to_string());

        self.get(url).await
    }
}

#[async_trait]
impl MangaSource for ReMangaSource {
    fn supports_updates(&self) -> bool {
        true
    }
    async fn facets(&self) -> SourceResult<Vec<Facet>> {
        Ok(self.terms().await?.iter().map(|t| t.0.clone()).collect())
    }
    async fn candidates(
        &self,
        q: &Query,
        filters: &Filters,
        page: u32,
    ) -> SourceResult<Candidates> {
        #[derive(serde::Deserialize)]
        struct Card {
            #[serde(flatten)]
            item: ReMangaSearchItem,
            genres: Vec<ReMangaNamedEntity>,
            categories: Vec<ReMangaNamedEntity>,
        }
        #[derive(serde::Deserialize)]
        struct Catalog {
            next: Option<PageLink>,
            results: Vec<Card>,
        }
        let mut url = Url::parse(BASE_URL)?.join("api/v2/search/catalog/")?;
        let order = match filters.sort {
            Sort::Updated => "-chapter_date",
            Sort::Rating => "-avg_rating",
            Sort::Newest => "-id",
            Sort::Popular => "-views",
        };
        url.query_pairs_mut()
            .append_pair("ordering", order)
            .append_pair("count", "30")
            .append_pair("page", &page.to_string());
        if !q.title.is_empty() {
            url.query_pairs_mut().append_pair("search", &q.title);
        }
        let multiple = q.any_genre
            && q.facets
                .iter()
                .filter(|f| !f.excluded && f.facet.kind == FacetKind::Genre)
                .count()
                > 1;
        for f in &q.facets {
            if f.excluded || multiple && f.facet.kind == FacetKind::Genre {
                continue;
            }
            let key = if f.facet.kind == FacetKind::Genre {
                "genres"
            } else {
                "categories"
            };
            let (_, id) = self
                .terms()
                .await?
                .iter()
                .find(|t| t.0 == f.facet)
                .ok_or("Unknown facet")?;
            url.query_pairs_mut().append_pair(key, &id.to_string());
        }
        let dto: Catalog = self.get(url).await?;
        let rows = dto
            .results
            .into_iter()
            .filter(|card| {
                matches_terms(q, |f| {
                    let list = if f.kind == FacetKind::Genre {
                        &card.genres
                    } else {
                        &card.categories
                    };
                    list.iter().any(|e| e.name == f.name)
                })
            })
            .map(|r| domain::SearchResult::from(r.item))
            .filter(|r| matches_title(q, r))
            .map(|r| (r, None))
            .collect();
        Ok(Candidates {
            rows,
            more: dto.next.is_some(),
            verify: false,
        })
    }
    async fn resolve(&self, slug: &str, _: &Query, _: bool) -> SourceResult<Option<i64>> {
        #[derive(serde::Deserialize)]
        struct Upload {
            upload_date: Option<String>,
            is_published: bool,
        }
        #[derive(serde::Deserialize)]
        struct Recent {
            results: Vec<Upload>,
        }
        let title = self.get_title(slug).await?;
        let times = stream::iter(title.branches.into_iter().filter(|b| b.count_chapters > 0))
            .map(|branch| async move {
                let mut url = Url::parse(BASE_URL)?.join(CHAPTERS_ENDPOINT)?;
                url.query_pairs_mut()
                    .append_pair("branch_id", &branch.id.to_string())
                    .append_pair("ordering", "-upload_date")
                    .append_pair("count", "1");
                let recent: Recent = self.get(url).await?;
                Ok(recent
                    .results
                    .into_iter()
                    .filter(|r| r.is_published)
                    .filter_map(|r| crate::dates::timestamp(r.upload_date.as_deref()?))
                    .max())
            })
            .buffer_unordered(2)
            .collect::<Vec<SourceResult<Option<i64>>>>()
            .await;
        Ok(times
            .into_iter()
            .collect::<SourceResult<Vec<_>>>()?
            .into_iter()
            .flatten()
            .max())
    }

    fn referer(&self) -> &'static str {
        "https://remanga.org/"
    }
    fn id(&self) -> SourceId {
        SourceId::new(Self::SOURCE_ID)
    }

    async fn original_names(&self, slug: &str) -> SourceResult<Vec<String>> {
        Ok(self
            .get_title(slug)
            .await?
            .another_name
            .into_iter()
            .collect())
    }

    async fn get_info(&self, slug: &str) -> SourceResult<MangaInfo> {
        let title = self.get_title(slug).await?;

        Ok(title.into())
    }

    async fn get_chapters(&self, slug: &str) -> SourceResult<Vec<Chapter>> {
        let title = self.get_title(slug).await?;

        let manga = MangaId {
            source: self.id(),
            external_id: title.dir,
        };
        let mut branches = title.branches;
        branches.sort_by_key(|b| std::cmp::Reverse(b.count_chapters));
        let mut results = stream::iter(branches)
            .map(|branch| async move {
                (
                    branch.id,
                    ReMangaSource::get_chapters(self, branch.id).await,
                )
            })
            .buffered(2);
        let mut all = vec![];
        let mut failure = None;
        while let Some((id, res)) = results.next().await {
            match res {
                Ok(rows) => all.extend(
                    rows.into_iter()
                        .map(|row| row.into_domain(manga.clone(), id)),
                ),
                Err(err) => failure = Some(err),
            }
        }
        if all.is_empty()
            && let Some(err) = failure
        {
            return Err(err);
        }
        Ok(all)
    }
    async fn get_pages(
        &self,
        chapter: &Chapter,
        translation: &Translation,
    ) -> SourceResult<Vec<ChapterPage>> {
        let chapter_id = chapter.external_id.parse::<u64>()?;

        let content = self.fetch_chapter_content(chapter_id).await?;

        if content.branch_id.to_string() != translation.external_id {
            return Err("Unexpected ReManga translation branch".into());
        }

        if (content.is_paid && !content.is_bought) || content.pages.iter().all(Vec::is_empty) {
            return Err("ReManga chapter has no accessible pages".into());
        }

        Ok(content.into_domain_pages())
    }
    async fn search(&self, query: &str, page: u32) -> SourceResult<SearchPage> {
        if page == 0 {
            return Err("Page must be greater than zero".into());
        }

        Ok(self.fetch_search(query, page).await?.into())
    }
}
