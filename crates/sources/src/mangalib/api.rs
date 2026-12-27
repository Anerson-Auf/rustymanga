use crate::mangalib::dto::{MangaLibChapterContent, MangaLibSearchResponse};

use super::dto::{ApiResponse, MangaLibChapter, MangaLibInfo};
use super::throttle::send;
use application::catalog::{Facet, FacetKind};
use application::ports::{MangaSource, SourceResult};
use domain::{Chapter, ChapterPage, MangaId, MangaInfo, SearchPage, SourceId, Translation};
use reqwest::{
    Client,
    header::{ACCEPT, HeaderMap, HeaderValue, REFERER, USER_AGENT},
};
use serde::de::DeserializeOwned;

pub(super) fn facet_param(
    terms: &[(Facet, u64)],
    facet: &Facet,
    excluded: bool,
) -> SourceResult<(&'static str, u64)> {
    let name = application::reader::normalized(&facet.name);
    let (_, id) = terms
        .iter()
        .find(|(t, _)| t.kind == facet.kind && application::reader::normalized(&t.name) == name)
        .ok_or("Неизвестный жанр или тег")?;
    let key = match (facet.kind, excluded) {
        (FacetKind::Genre, false) => "genres[]",
        (FacetKind::Genre, true) => "genres_exclude[]",
        (FacetKind::Tag, false) => "tags[]",
        (FacetKind::Tag, true) => "tags_exclude[]",
    };
    Ok((key, *id))
}

pub struct MangaLibSource {
    name: &'static str,
    origin: &'static str,
    client: Client,
    filters: tokio::sync::OnceCell<Vec<(Facet, u64)>>,
}

impl MangaLibSource {
    pub const SOURCE_ID: &str = "mangalib";
    const BASE_URL: &str = "https://api.cdnlibs.org/api/manga";
    const SITE_ID: &str = "1";
    const REFERER: &str = "https://mangalib.me/";
    const MANGA_FIELDS: &[&str] = &[
        "eng_name",
        "type_id",
        "summary",
        "genres",
        "tags",
        "authors",
        "artists",
        "publisher",
        "teams",
    ];

    pub fn new() -> SourceResult<Self> {
        Self::routed(false, None)
    }
    pub fn slashlib() -> SourceResult<Self> {
        Self::routed(true, None)
    }
    pub(crate) fn routed(slash: bool, proxy: Option<&str>) -> SourceResult<Self> {
        if slash {
            Self::provider("slashlib", "2", super::SLASHLIB_ORIGIN, proxy)
        } else {
            Self::provider(Self::SOURCE_ID, Self::SITE_ID, Self::REFERER, proxy)
        }
    }
    fn provider(
        name: &'static str,
        site: &'static str,
        origin: &'static str,
        proxy: Option<&str>,
    ) -> SourceResult<Self> {
        let client = crate::network::client(proxy)?
            .timeout(std::time::Duration::from_secs(15))
            .default_headers(Self::setup_headers(site, origin))
            .build()?;

        Ok(Self {
            client,
            name,
            origin,
            filters: Default::default(),
        })
    }

    fn setup_headers(site: &'static str, origin: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(USER_AGENT, HeaderValue::from_static("MangaReader/0.1.0"));
        headers.insert("site-id", HeaderValue::from_static(site));
        headers.insert(REFERER, HeaderValue::from_static(origin));
        headers
    }

    async fn terms(&self) -> SourceResult<&Vec<(Facet, u64)>> {
        self.filters
            .get_or_try_init(|| async {
                #[derive(serde::Deserialize)]
                struct Term {
                    id: u64,
                    name: String,
                }
                #[derive(serde::Deserialize)]
                struct Filters {
                    tags: Vec<Term>,
                    genres: Vec<Term>,
                }
                let terms: Filters = Self::execute(
                    self.client
                        .get("https://api.cdnlibs.org/api/constants")
                        .query(&[("fields[]", "tags"), ("fields[]", "genres")]),
                )
                .await?;
                Ok::<_, application::ports::SourceError>(
                    [
                        (FacetKind::Genre, terms.genres),
                        (FacetKind::Tag, terms.tags),
                    ]
                    .into_iter()
                    .flat_map(|(key, list)| {
                        list.into_iter().map(move |term| {
                            (
                                Facet {
                                    name: term.name,
                                    kind: key,
                                },
                                term.id,
                            )
                        })
                    })
                    .collect(),
                )
            })
            .await
    }
    fn mapped(&self, response: MangaLibSearchResponse) -> SearchPage {
        let mut page: SearchPage = response.into();
        for item in &mut page.results {
            item.id.source = self.id();
        }
        page
    }
    async fn execute<T>(request: reqwest::RequestBuilder) -> SourceResult<T>
    where
        T: DeserializeOwned,
    {
        let body = send(request).await?.bytes().await?;
        let mut deserializer = serde_json::Deserializer::from_slice(&body);
        let response: ApiResponse<T> = serde_path_to_error::deserialize(&mut deserializer)?;
        deserializer.end()?;
        Ok(response.data)
    }
    pub async fn fetch_chapter_content(
        &self,
        chapter: &Chapter,
        translation: &Translation,
    ) -> SourceResult<MangaLibChapterContent> {
        let mut url = reqwest::Url::parse("https://api.cdnlibs.org/api/manga/")?;

        url.path_segments_mut()
            .map_err(|_| "Invalid MangaLib URL")?
            .pop_if_empty()
            .push(&chapter.manga_id.external_id)
            .push("chapter");

        url.query_pairs_mut().append_pair("number", &chapter.number);
        if !translation.external_id.is_empty() {
            url.query_pairs_mut()
                .append_pair("branch_id", &translation.external_id);
        }
        if let Some(volume) = chapter.volume.as_deref() {
            url.query_pairs_mut().append_pair("volume", volume);
        }

        #[derive(serde::Deserialize)]
        struct Response {
            data: MangaLibChapterContent,
        }

        let response = send(self.client.get(url)).await?.json::<Response>().await?;

        Ok(response.data)
    }
    pub async fn fetch_search(
        &self,
        query: &str,
        page: u32,
    ) -> SourceResult<MangaLibSearchResponse> {
        let response = send(
            self.client
                .get(Self::BASE_URL)
                .query(&[("q", query), ("page", &page.to_string())]),
        )
        .await?
        .json::<MangaLibSearchResponse>()
        .await?;

        Ok(response)
    }
}

#[async_trait::async_trait]
impl MangaSource for MangaLibSource {
    fn referer(&self) -> &'static str {
        self.origin
    }
    fn supports_catalog(&self, _tag_count: usize) -> bool {
        true
    }
    async fn catalog(&self, tags: &[String], page: u32) -> SourceResult<SearchPage> {
        self.filtered(
            &application::catalog::Query {
                include: tags.to_vec(),
                ..Default::default()
            },
            &Default::default(),
            page,
        )
        .await
    }
    fn supports_updates(&self) -> bool {
        true
    }
    async fn candidates(
        &self,
        q: &application::catalog::Query,
        filters: &application::catalog::Filters,
        page: u32,
    ) -> SourceResult<application::timeline::Candidates> {
        if filters.sort != application::catalog::Sort::Updated
            || (!q.facets.is_empty()
                || !q.title.is_empty()
                || !q.include.is_empty()
                || !q.exclude.is_empty())
        {
            return Ok(self.filtered(q, filters, page).await?.into());
        }
        let dto: MangaLibSearchResponse = send(
            self.client
                .get("https://api.cdnlibs.org/api/latest-updates")
                .query(&[("page", page)]),
        )
        .await?
        .json()
        .await?;
        let dates = dto
            .data
            .iter()
            .map(|r| r.last_item_at.as_deref().and_then(crate::dates::timestamp))
            .collect::<Vec<_>>();
        let data = self.mapped(dto);
        Ok(application::timeline::Candidates {
            rows: data.results.into_iter().zip(dates).collect(),
            more: data.has_next,
            verify: false,
        })
    }
    async fn resolve(
        &self,
        slug: &str,
        _: &application::catalog::Query,
        _: bool,
    ) -> SourceResult<Option<i64>> {
        #[derive(serde::Deserialize)]
        struct Branch {
            created_at: Option<String>,
        }
        #[derive(serde::Deserialize)]
        struct Row {
            branches: Vec<Branch>,
        }
        let mut url = reqwest::Url::parse(Self::BASE_URL)?;
        url.path_segments_mut()
            .map_err(|_| "Invalid URL")?
            .pop_if_empty()
            .push(slug)
            .push("chapters");
        let chapters: Vec<Row> = Self::execute(self.client.get(url)).await?;
        Ok(chapters
            .into_iter()
            .flat_map(|r| r.branches)
            .filter_map(|b| crate::dates::timestamp(b.created_at.as_deref()?))
            .max())
    }
    fn advanced_search(&self) -> bool {
        true
    }
    async fn facets(&self) -> SourceResult<Vec<Facet>> {
        Ok(self.terms().await?.iter().map(|t| t.0.clone()).collect())
    }
    async fn tags(&self) -> SourceResult<Vec<String>> {
        Ok(self
            .terms()
            .await?
            .iter()
            .map(|t| t.0.name.clone())
            .collect())
    }
    async fn filtered(
        &self,
        q: &application::catalog::Query,
        filters: &application::catalog::Filters,
        page: u32,
    ) -> SourceResult<SearchPage> {
        use application::catalog::Sort;
        let mut request = self
            .client
            .get(Self::BASE_URL)
            .query(&[("page", page)])
            .query(&[("fields[]", "rate")]);
        if let Some((site, credit)) = &q.credit {
            use domain::manga::Role;
            if site != &self.id() {
                return Err("Связь другого каталога".into());
            }
            let model = match credit.role {
                Role::Author | Role::Artist | Role::AuthorArtist => "people",
                Role::Publisher => "publisher",
                Role::Team => "team",
            };
            request = request
                .query(&[
                    ("target_model", model),
                    ("site_id[]", if self.name == "slashlib" { "2" } else { "1" }),
                ])
                .query(&[("target_id", credit.id)]);
        }
        if !q.title.is_empty() {
            request = request.query(&[("q", &q.title)]);
        }
        if filters.sort != Sort::Popular || q.title.is_empty() {
            let sort = match filters.sort {
                Sort::Popular => "views",
                Sort::Updated => "last_chapter_at",
                Sort::Rating => "rate_avg",
                Sort::Newest => "created_at",
            };
            request = request.query(&[("sort_by", sort), ("sort_type", "desc")]);
        }
        if !filters.hidden.is_empty() {
            for (id, name) in [
                (1, "Манга"),
                (4, "OEL-манга"),
                (5, "Манхва"),
                (6, "Маньхуа"),
                (8, "Руманга"),
                (9, "Комикс"),
            ] {
                if !filters.hidden.iter().any(|h| h == name) {
                    request = request.query(&[("types[]", id)])
                }
            }
        }
        // The catalogue defaults to OR within each category.
        if !q.facets.is_empty() || q.include.len() > 1 {
            request = request.query(&[
                ("genres_mode", if q.any_genre { "or" } else { "and" }),
                ("tags_mode", "and"),
            ]);
        }
        for selection in &q.facets {
            let (field, id) =
                facet_param(self.terms().await?, &selection.facet, selection.excluded)?;
            request = request.query(&[(field, id)]);
        }
        for (excluded, tags) in [(false, &q.include), (true, &q.exclude)] {
            for tag in tags {
                let normalized = application::reader::normalized(tag);
                let name = match normalized.as_str() {
                    "экшен" => "боевик",
                    "школьная жизнь" => "школа",
                    s => s,
                };
                let (facet, _) = self
                    .terms()
                    .await?
                    .iter()
                    .find(|(t, _)| application::reader::normalized(&t.name) == name)
                    .ok_or("Неизвестный тег")?;
                let (key, id) = facet_param(self.terms().await?, facet, excluded)?;
                request = request.query(&[(key, id)]);
            }
        }
        Ok(self.mapped(send(request).await?.json().await?))
    }
    fn id(&self) -> SourceId {
        SourceId::new(self.name)
    }

    async fn original_names(&self, slug: &str) -> SourceResult<Vec<String>> {
        #[derive(serde::Deserialize)]
        struct Names {
            #[serde(rename = "otherNames")]
            names: Option<Vec<String>>,
        }
        let request = self
            .client
            .get(format!("{}/{slug}", Self::BASE_URL))
            .query(&[("fields[]", "otherNames")]);
        Ok(Self::execute::<Names>(request)
            .await?
            .names
            .unwrap_or_default())
    }

    async fn get_info(&self, slug: &str) -> SourceResult<MangaInfo> {
        let url = format!("{}/{slug}", Self::BASE_URL);
        let query: Vec<_> = Self::MANGA_FIELDS
            .iter()
            .map(|&field| ("fields[]", field))
            .collect();
        let request = self.client.get(url).query(&query);
        let dto: MangaLibInfo = Self::execute(request).await?;

        let mut info: MangaInfo = dto.into();
        info.id.source = self.id();
        Ok(info)
    }

    async fn get_chapters(&self, slug: &str) -> SourceResult<Vec<Chapter>> {
        let url = format!("{}/{slug}/chapters", Self::BASE_URL);
        let request = self.client.get(url);
        let chapters: Vec<MangaLibChapter> = Self::execute(request).await?;

        let manga_id = MangaId {
            source: self.id(),
            external_id: slug.to_owned(),
        };

        Ok(chapters
            .into_iter()
            .map(|chapter| chapter.into_domain(manga_id.clone()))
            .collect())
    }
    async fn get_pages(
        &self,
        chapter: &Chapter,
        translation: &Translation,
    ) -> SourceResult<Vec<ChapterPage>> {
        if translation.access.locked() {
            return Err("Доступ к переводу ограничен".into());
        }
        let content = self.fetch_chapter_content(chapter, translation).await?;

        if !translation.external_id.is_empty()
            && content.branch_id.map(|n| n.to_string()).as_ref() != Some(&translation.external_id)
        {
            return Err("Unexpected MangaLib translation branch".into());
        }

        Ok(content.into_domain_pages())
    }
    async fn search(&self, query: &str, page: u32) -> SourceResult<SearchPage> {
        if page == 0 {
            return Err("Page must be greater than zero".into());
        }

        Ok(self.mapped(self.fetch_search(query, page).await?))
    }
}
