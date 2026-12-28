use application::catalog::{Facet, FacetKind, Filters, Query, Sort};
use application::ports::{MangaSource, SourceResult};
use application::timeline::{Candidates, matches_terms, matches_title};
use domain::*;
use regex::Regex;
use reqwest::{Client, Url};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub enum Site {
    Buff,
    Read,
    Com,
}
use Site::*;
type CatalogLoader =
    Box<dyn Fn(Url) -> futures::future::BoxFuture<'static, SourceResult<String>> + Send + Sync>;
pub struct WebSource {
    com_catalog: Option<CatalogLoader>,
    site: Site,
    http: Client,
    routed: bool,
    terms: tokio::sync::OnceCell<Vec<(Facet, u64)>>,
}
fn select(s: &str) -> Selector {
    Selector::parse(s).expect("static selector")
}
fn text(root: ElementRef<'_>, css: &str) -> String {
    root.select(&select(css))
        .next()
        .map(|el| {
            el.text()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}
fn image(el: ElementRef<'_>) -> Option<&str> {
    el.attr("data-src")
        .or_else(|| el.attr("src"))
        .or_else(|| el.attr("data-original"))
}
fn data(body: &str) -> SourceResult<Value> {
    let (_, json) = body.split_once("window.__DATA__").ok_or("Нет данных")?;
    let (_, json) = json.split_once('=').ok_or("Нет JSON")?;
    Ok(serde_json::Deserializer::from_str(json)
        .into_iter::<Value>()
        .next()
        .ok_or("Пустой ответ")??)
}
#[cfg(any(windows, test))]
fn public_buff_metadata(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("mangabuff.ru")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && ((url.path() == "/search"
            && url
                .query_pairs()
                .all(|(key, _)| matches!(key.as_ref(), "q" | "page")))
            || (url.path() == "/manga"
                && url.query_pairs().all(|(k, v)| match k.as_ref() {
                    "page" | "genres[]" | "tags[]" => v.parse::<u64>().is_ok(),
                    "genres_mode" => matches!(v.as_ref(), "all" | "any"),
                    "sort" => matches!(
                        v.as_ref(),
                        "real_views" | "updated_at" | "rating" | "created_at"
                    ),
                    _ => false,
                }))
            || (url.query().is_none()
                && url
                    .path()
                    .trim_end_matches('/')
                    .strip_prefix("/manga/")
                    .is_some_and(|slug| {
                        !slug.is_empty()
                            && slug
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                    })))
}

#[cfg(windows)]
fn windows_metadata(url: &Url) -> SourceResult<String> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Нет SystemRoot")?)
        .join("System32")
        .join("curl.exe");
    let output = Command::new(exe)
        .creation_flags(0x08000000)
        .args([
            "--disable",
            "--globoff",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--max-time",
            "7",
            "--max-filesize",
            "8388608",
            "--user-agent",
            "RustyManga/0.1",
            "--referer",
            "https://mangabuff.ru/",
            "--",
            url.as_str(),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() || output.stdout.len() > 8 * 1024 * 1024 {
        return Err("Нет соединения с каталогом MangaBuff".into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

impl WebSource {
    pub fn new(site: Site) -> SourceResult<Self> {
        Self::routed(site, None)
    }
    pub(crate) fn routed(site: Site, proxy: Option<&str>) -> SourceResult<Self> {
        Ok(Self {
            site,
            com_catalog: None,
            routed: proxy.is_some(),
            terms: Default::default(),
            http: crate::network::client(proxy)?
                .cookie_store(site == Buff)
                .user_agent("RustyManga/0.1")
                .timeout(Duration::from_secs(12))
                .build()?,
        })
    }
    pub fn com_with_profile<F, Fut>(proxy: Option<&str>, load: F) -> SourceResult<Self>
    where
        F: Fn(Url) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = SourceResult<String>> + Send + 'static,
    {
        let mut src = Self::routed(Com, proxy)?;
        src.com_catalog = Some(Box::new(move |url| Box::pin(load(url))));
        Ok(src)
    }

    async fn metadata(&self, url: Url) -> SourceResult<String> {
        if self.site != Com {
            return self.get(url).await;
        }
        let response = crate::network::send(
            "com-x.life",
            self.http.get(url.clone()).header("Referer", self.referer()),
        )
        .await?;
        if crate::network::com_check(response.url(), response.status())
            && let Some(load) = &self.com_catalog
        {
            drop(response);
            let result = load(url).await;
            if result.is_ok() {
                crate::network::com_profile_connected();
            }
            return result;
        }
        Self::body(response.error_for_status()?).await
    }
    fn abs(&self, path: &str) -> Option<Url> {
        Url::parse(self.referer())
            .ok()?
            .join(path)
            .ok()
            .filter(|u| u.scheme() == "https")
    }
    fn url(&self, path: &str) -> SourceResult<Url> {
        let u = self.abs(path).ok_or("Некорректный адрес")?;
        if u.origin() != Url::parse(self.referer())?.origin() {
            return Err("Неожиданный домен".into());
        }
        Ok(u)
    }
    async fn get(&self, url: Url) -> SourceResult<String> {
        let response = crate::network::send(
            self.id().as_str(),
            self.http.get(url.clone()).header("Referer", self.referer()),
        )
        .await;
        #[cfg(windows)]
        if self.site == Buff
            && !self.routed
            && public_buff_metadata(&url)
            && response.as_ref().is_err_and(|e| {
                e.downcast_ref::<reqwest::Error>()
                    .is_some_and(|e| e.is_connect())
            })
        {
            return tokio::task::spawn_blocking(move || windows_metadata(&url)).await?;
        }
        Self::body(response?.error_for_status()?).await
    }
    async fn body(mut resp: reqwest::Response) -> SourceResult<String> {
        let mut body = Vec::new();
        while let Some(part) = resp.chunk().await? {
            if body.len() + part.len() > 8 * 1024 * 1024 {
                return Err("Слишком большой ответ".into());
            }
            body.extend_from_slice(&part);
        }
        Ok(String::from_utf8(body)?)
    }
    async fn terms(&self) -> SourceResult<&Vec<(Facet, u64)>> {
        self.terms
            .get_or_try_init(|| async {
                let mut list = vec![];
                match self.site {
                    Com => return Ok(list),
                    Read => {
                        let html = tokio::time::timeout(
                            Duration::from_secs(4),
                            self.get(self.url("/list")?),
                        )
                        .await??;
                        let (_, tail) = html
                            .split_once("window.__FILTERS.genre")
                            .ok_or("Missing genres")?;
                        let (_, tail) = tail.split_once('=').ok_or("Missing genre list")?;
                        let dict = serde_json::Deserializer::from_str(tail)
                            .into_iter::<std::collections::BTreeMap<String, String>>()
                            .next()
                            .ok_or("Empty genres")??;
                        for (id, name) in dict {
                            list.push((
                                Facet {
                                    kind: FacetKind::Genre,
                                    name,
                                },
                                id.parse()?,
                            ))
                        }
                    }
                    Buff => {
                        let html = self.get(self.url("/manga")?).await?;
                        let doc = Html::parse_document(&html);
                        for (kind, selector) in [
                            (FacetKind::Genre, "#filter-genres option"),
                            (FacetKind::Tag, "#filter-tags option"),
                        ] {
                            for opt in doc.select(&select(selector)) {
                                if let Some(id) = opt.attr("value").and_then(|v| v.parse().ok()) {
                                    list.push((
                                        Facet {
                                            kind,
                                            name: opt.text().collect::<String>().trim().to_string(),
                                        },
                                        id,
                                    ));
                                }
                            }
                        }
                    }
                }
                if list.is_empty() {
                    return Err("Empty filter dictionary".into());
                }
                Ok(list)
            })
            .await
    }
    async fn read_catalog(&self, q: &Query, sort: Sort, page: u32) -> SourceResult<Candidates> {
        let mut url = self.url("/api/catalog/search")?;
        let order = match sort {
            Sort::Updated => "DATE_UPDATE",
            Sort::Newest => "DATE_CREATE",
            Sort::Rating => "USER_RATING",
            Sort::Popular => "RATING",
        };
        url.query_pairs_mut()
            .append_pair("sortType", order)
            .append_pair("offset", &((u64::from(page) - 1) * 50).to_string())
            .append_pair("q", &q.title);
        let body = tokio::time::timeout(Duration::from_secs(5), self.get(url)).await??;
        self.read_rows(q, sort, &body)
    }
    fn read_rows(&self, q: &Query, sort: Sort, body: &str) -> SourceResult<Candidates> {
        let data: Value = serde_json::from_str(body)?;
        let mut rows = vec![];
        for r in data["list"].as_array().ok_or("Missing results")? {
            let (Some(name), Some(path)) =
                (r["name"].as_str(), r["elementId"]["linkName"].as_str())
            else {
                continue;
            };
            if !q.facets.is_empty()
                && !r["elements"].as_array().is_some_and(|terms| {
                    matches_terms(q, |f| {
                        terms
                            .iter()
                            .any(|t| t["typeName"] == "genre" && t["name"] == f.name)
                    })
                })
            {
                continue;
            }
            let mut item = self.item(format!("/{path}"), name.to_owned(), r["picUrl"].as_str());
            item.kind = r["category"]["name"].as_str().map(|name| match name {
                "Манга" => MangaKind::Manga,
                "Манхва" => MangaKind::Manhwa,
                "Маньхуа" => MangaKind::Manhua,
                other => MangaKind::Other(other.to_string()),
            });
            let stamp = r["lastUpdate"].as_str().and_then(crate::dates::timestamp);
            if sort != Sort::Updated || stamp.is_some() {
                rows.push((item, stamp))
            }
        }
        let more = data["offset"].as_u64().unwrap_or_default() + 50
            < data["total"].as_u64().unwrap_or_default();
        Ok(Candidates {
            rows,
            more,
            verify: false,
        })
    }

    fn cards(&self, body: &str, page: u32) -> SourceResult<SearchPage> {
        let mut results = vec![];
        let has_next = if self.site == Read {
            let val: Value = serde_json::from_str(body)?;
            for row in val["list"].as_array().ok_or("Нет каталога")? {
                if let (Some(name), Some(path)) =
                    (row["name"].as_str(), row["elementId"]["linkName"].as_str())
                {
                    results.push(self.item(
                        format!("/{path}"),
                        name.to_owned(),
                        row["picUrl"].as_str(),
                    ))
                }
            }
            val["offset"].as_u64().unwrap_or(0) + val["limit"].as_u64().unwrap_or(0)
                < val["total"].as_u64().unwrap_or(0)
        } else {
            let doc = Html::parse_document(body);
            let style = Regex::new(r#"url\(['"]?([^)'"]+)"#)?;
            for card in doc.select(&select(if self.site == Buff {
                "a.cards__item"
            } else {
                "#dle-content .readed, #dle-content a.poster"
            })) {
                let link = card.attr("href").or_else(|| {
                    card.select(&select(".readed__title a"))
                        .next()?
                        .attr("href")
                });
                let name = text(card, ".cards__name,.readed__title a,.poster__title");
                let cover = card
                    .select(&select("img"))
                    .next()
                    .and_then(image)
                    .or_else(|| {
                        style
                            .captures(card.select(&select(".cards__img")).next()?.attr("style")?)?
                            .get(1)
                            .map(|m| m.as_str())
                    });
                if let Some(u) = link.and_then(|p| self.url(p).ok())
                    && !name.is_empty()
                {
                    let mut item = self.item(u.path().into(), name, cover);
                    let info = text(card, ".cards__info");
                    item.kind = match info.split(',').next().unwrap_or_default().trim() {
                        "Манга" => Some(MangaKind::Manga),
                        "Манхва" => Some(MangaKind::Manhwa),
                        "Маньхуа" => Some(MangaKind::Manhua),
                        "" => None,
                        s => Some(MangaKind::Other(s.to_owned())),
                    };
                    results.push(item)
                }
            }
            if results.is_empty()
                && doc
                    .select(&select(".not-found,.message-info__content"))
                    .next()
                    .is_none()
            {
                return Err("Сайт не вернул каталог".into());
            }
            doc.select(&select("a[rel=next],.pagination__pages a,.pagination a"))
                .any(|el| {
                    el.attr("rel") == Some("next")
                        || el.text().collect::<String>().trim() == (page + 1).to_string()
                })
        };
        Ok(SearchPage {
            results,
            page,
            has_next,
        })
    }
    fn item(&self, external_id: String, title: String, cover: Option<&str>) -> SearchResult {
        SearchResult {
            id: MangaId {
                source: self.id(),
                external_id,
            },
            title,
            original_title: None,
            english_title: None,
            cover_url: cover
                .and_then(|s| self.abs(s))
                .map(|u| u.to_string().replace("/x180/img/", "/img/")),
            year: None,
            rating: None,
            kind: None,
        }
    }
    fn chapters(&self, body: &str, slug: &str) -> SourceResult<Vec<Chapter>> {
        let mut list = vec![];
        let mut push = |external_id: String,
                        volume: Option<String>,
                        number: String,
                        title: String,
                        team: Option<String>,
                        locked: bool| {
            if !number.is_empty() {
                list.push(Chapter {
                    manga_id: MangaId {
                        source: self.id(),
                        external_id: slug.to_owned(),
                    },
                    external_id,
                    volume,
                    number,
                    title: (!title.is_empty()).then_some(title),
                    translations: vec![Translation {
                        external_id: team.clone().unwrap_or_default(),
                        team,
                        access: if locked {
                            domain::Access::Closed {
                                paid: false,
                                opens_at: None,
                            }
                        } else {
                            domain::Access::Open
                        },
                    }],
                })
            }
        };
        if self.site == Com {
            let d = data(body)?;
            let news = d["news_id"].as_u64().ok_or("Нет ID")?;
            let re = Regex::new(r"(?i)(?:глава\s*|\d+\s*-\s*)(\d+(?:\.\d+)?)")?;
            for row in d["chapters"].as_array().ok_or("Нет глав")? {
                let Some(id) = row["id"].as_u64() else {
                    continue;
                };
                let title = row["title"].as_str().unwrap_or("");
                let number = re
                    .captures(title)
                    .map(|c| c[1].to_string())
                    .unwrap_or_else(|| {
                        row["number"]
                            .as_f64()
                            .map(|n| n.to_string())
                            .unwrap_or_default()
                    });
                push(
                    format!("/reader/{news}/{id}"),
                    None,
                    number,
                    title.into(),
                    None,
                    false,
                )
            }
        } else {
            let doc = Html::parse_document(body);
            let pattern = Regex::new(r"/vol(\d+)/(\d+(?:\.\d+)?)")?;
            for row in doc.select(&select("a.chapters__item,tr.item-row")) {
                let link = row.select(&select("a.chapter-link")).next().unwrap_or(row);
                let Some(path) = link.attr("href").and_then(|p| self.url(p).ok()) else {
                    continue;
                };
                if self.site == Buff {
                    push(
                        path.path().into(),
                        Some(text(row, ".chapters__volume span")),
                        text(row, ".chapters__value span"),
                        text(row, ".chapters__name"),
                        None,
                        false,
                    );
                } else {
                    let m = pattern.captures(path.path());
                    let num = row
                        .select(&select("td.item-title"))
                        .next()
                        .and_then(|el| el.attr("data-num"))
                        .and_then(|s| s.parse::<u64>().ok())
                        .map(|n| format!("{}", n as f64 / 10.))
                        .or_else(|| m.as_ref().map(|c| c[2].to_owned()));
                    if let Some(num) = num {
                        push(
                            path.to_string(),
                            m.map(|c| c[1].to_owned()),
                            num,
                            String::new(),
                            link.attr("title").map(str::to_owned),
                            row.select(&select("td.date.text-info")).next().is_some(),
                        )
                    }
                }
            }
        }
        if list.is_empty() {
            return Err("Нет доступных глав".into());
        }
        Ok(list)
    }
    pub(crate) fn pages(&self, body: &str) -> SourceResult<Vec<ChapterPage>> {
        let mut pages = vec![];
        let mut add = |path: &str, w: Option<u32>, h: Option<u32>| {
            if let Some(url) = self.abs(path) {
                pages.push(ChapterPage {
                    index: pages.len() as u32,
                    image_url: url.into(),
                    width: w,
                    height: h,
                })
            }
        };
        match self.site {
            Buff => {
                for el in Html::parse_document(body).select(&select(".reader__item img")) {
                    if let Some(src) = image(el) {
                        add(
                            src,
                            el.attr("width").and_then(|s| s.parse().ok()),
                            el.attr("height").and_then(|s| s.parse().ok()),
                        )
                    }
                }
            }
            Com => {
                let d = data(body)?;
                let host = d["host"].as_str().ok_or("Нет адреса")?;
                let host = match (host, d["host_ru"].as_str()) {
                    ("img.com-x.life", Some("rus.com-x.life")) => "rus.com-x.life",
                    _ => host,
                };
                for img in d["images"]
                    .as_array()
                    .ok_or("Нет страниц")?
                    .iter()
                    .filter_map(Value::as_str)
                {
                    add(&format!("https://{host}/comix/{img}"), None, None)
                }
            }
            Read => {
                if body.contains("purchase-form") || body.contains("требуется премиум")
                {
                    return Err("Платная глава".into());
                }
                let input = body
                    .split_once("rm_h.readerInit(")
                    .or_else(|| body.split_once("rm_h.readerDoInit("))
                    .ok_or("Нет данных страниц")?
                    .1
                    .split(");")
                    .next()
                    .unwrap_or("");
                let fields = Regex::new(
                    r#"\[\s*['"]([^'"]*)['"]\s*,\s*['"]([^'"]*)['"]\s*,\s*['"]([^'"]+)['"]"#,
                )?;
                for c in fields.captures_iter(input) {
                    let (a, b, end) = (&c[1], &c[2], &c[3]);
                    let path = if b.is_empty() && end.starts_with("/static/") {
                        end.into()
                    } else if b.ends_with("/manga/") {
                        format!("{a}{end}")
                    } else {
                        format!("{b}{a}{end}")
                    };
                    add(&path.replace(r"\/", "/"), None, None)
                }
            }
        }
        if pages.is_empty() {
            return Err("Нет страниц".into());
        }
        Ok(pages)
    }
}
#[async_trait::async_trait]
impl MangaSource for WebSource {
    fn supports_updates(&self) -> bool {
        self.site != Com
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
        if self.site == Read {
            return self.read_catalog(q, filters.sort, page).await;
        }
        if self.site != Buff {
            return Err("Catalogue unavailable".into());
        }
        if !q.title.is_empty() {
            // The title endpoint ranks by relevance. Resolve a bounded page before merging it.
            use futures::{StreamExt, stream};
            let cards = self.search(&q.title, page).await?;
            let mut rows = stream::iter(cards.results.into_iter().filter(|r| matches_title(q, r)))
                .map(|r| async move {
                    let stamp = self
                        .resolve(&r.id.external_id, q, filters.sort == Sort::Updated)
                        .await?;
                    Ok((r, stamp))
                })
                .buffered(2)
                .collect::<Vec<SourceResult<_>>>()
                .await
                .into_iter()
                .collect::<SourceResult<Vec<_>>>()?;
            rows.retain(|(_, t)| t.is_some());
            rows.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
            return Ok(Candidates {
                rows,
                more: cards.has_next,
                verify: false,
            });
        }
        let mut url = self.url("/manga")?;
        let order = match filters.sort {
            Sort::Updated => "updated_at",
            Sort::Newest => "created_at",
            Sort::Rating => "rating",
            Sort::Popular => "real_views",
        };
        url.query_pairs_mut()
            .append_pair("sort", order)
            .append_pair("page", &page.to_string());
        url.query_pairs_mut()
            .append_pair("genres_mode", if q.any_genre { "any" } else { "all" });
        for f in &q.facets {
            if f.excluded {
                continue;
            }
            let key = if f.facet.kind == FacetKind::Genre {
                "genres[]"
            } else {
                "tags[]"
            };
            let (_, id) = self
                .terms()
                .await?
                .iter()
                .find(|t| t.0 == f.facet)
                .ok_or("Unknown facet")?;
            url.query_pairs_mut().append_pair(key, &id.to_string());
        }
        let cards = self.cards(&self.get(url).await?, page)?;
        let mut data = Candidates::from(cards);
        data.verify = q.facets.iter().any(|f| f.excluded);
        Ok(data)
    }

    async fn resolve(&self, slug: &str, q: &Query, dated: bool) -> SourceResult<Option<i64>> {
        let body = match self.get(self.url(slug)?).await {
            Err(e)
                if e.downcast_ref::<reqwest::Error>().and_then(|e| e.status())
                    == Some(reqwest::StatusCode::NOT_FOUND) =>
            {
                return Ok(None);
            }
            other => other?,
        };
        let doc = Html::parse_document(&body);
        let terms = doc
            .select(&select("a.tags__item"))
            .filter_map(|a| {
                let href = a.attr("href")?;
                let kind = if href.contains("/genres/") {
                    FacetKind::Genre
                } else if href.contains("tags[]=") {
                    FacetKind::Tag
                } else {
                    return None;
                };
                Some(Facet {
                    kind,
                    name: a.text().collect::<String>().trim().to_owned(),
                })
            })
            .collect::<Vec<_>>();
        if (!q.facets.is_empty() && terms.is_empty()) || !matches_terms(q, |f| terms.contains(f)) {
            return Ok(None);
        }
        if !dated {
            return Ok(Some(0));
        }
        // Buff supplies a calendar day only. Use its lower bound in Moscow.
        Ok(doc
            .select(&select("a.chapters__item[data-chapter-date]"))
            .filter_map(|a| {
                let mut parts = a.attr("data-chapter-date")?.split('.');
                let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
                crate::dates::timestamp(&format!("{y}-{m}-{d}T00:00:00+03:00"))
            })
            .max())
    }

    fn id(&self) -> SourceId {
        SourceId::new(match self.site {
            Buff => "mangabuff",
            Com => "com-x.life",
            Read => "readmanga",
        })
    }
    fn referer(&self) -> &'static str {
        match self.site {
            Buff => "https://mangabuff.ru/",
            Com => "https://com-x.life/",
            Read => "https://readmanga.me/",
        }
    }
    async fn search(&self, q: &str, page: u32) -> SourceResult<SearchPage> {
        if page == 0 {
            return Err("Неверная страница".into());
        }
        let mut url = self.url("/")?;
        match self.site {
            Read => {
                url.set_path("/api/catalog/search");
                url.query_pairs_mut()
                    .append_pair("q", q)
                    .append_pair("sortType", "RATING")
                    .append_pair("offset", &((page as u64 - 1) * 50).to_string());
            }
            Buff => {
                url.set_path("/search");
                url.query_pairs_mut()
                    .append_pair("q", q)
                    .append_pair("page", &page.to_string());
            }
            Com => {
                let mut segments = url.path_segments_mut().unwrap();
                segments.extend(["search", q]);
                if page > 1 {
                    segments.extend(["page", &page.to_string(), ""]);
                }
            }
        }
        self.cards(&self.metadata(url).await?, page)
    }
    fn supports_catalog(&self, count: usize) -> bool {
        self.site == Buff && count <= 1
    }
    async fn catalog(&self, tags: &[String], page: u32) -> SourceResult<SearchPage> {
        if self.site != Buff || tags.len() > 1 {
            return Err("Нет фильтра".into());
        }
        let mut url = if let Some(tag) = tags.first() {
            let tag = match application::reader::normalized(tag).as_str() {
                "боевик" => "Экшен",
                "школа" => "Школьная жизнь",
                _ => tag.as_str(),
            };
            let body = self.get(self.url("/genres")?).await?;
            let doc = Html::parse_document(&body);
            let a = doc
                .select(&select(".genre-tile"))
                .find(|a| {
                    application::reader::normalized(&text(*a, ".genre-tile__title"))
                        == application::reader::normalized(tag)
                })
                .ok_or("Нет жанра")?;
            self.url(a.attr("href").ok_or("Нет ссылки")?)?
        } else {
            self.url("/manga")?
        };
        url.query_pairs_mut().append_pair("page", &page.to_string());
        self.cards(&self.get(url).await?, page)
    }
    async fn get_info(&self, slug: &str) -> SourceResult<MangaInfo> {
        let body = self.metadata(self.url(slug)?).await?;
        let doc = Html::parse_document(&body);
        let root = doc.root_element();
        let title = text(root, ".manga__name,.cr-hero-names__main,.page__header h1");
        if title.is_empty() {
            return Err("Нет названия".into());
        }
        let desc = text(
            root,
            ".manga__description,.page__text,[itemprop=description]",
        );
        let tags = doc
            .select(&select(
                ".tags__item,.page__tags a,.creation-element-tags__item",
            ))
            .map(|el| Tag {
                name: el.text().collect::<String>().trim().into(),
            })
            .collect();
        let cover_url = doc
            .select(&select(
                ".manga__img img,.page__poster img,.cr-hero-poster__img",
            ))
            .next()
            .and_then(image)
            .and_then(|s| self.abs(s))
            .map(String::from)
            .unwrap_or_default();
        Ok(MangaInfo {
            id: MangaId {
                source: self.id(),
                external_id: slug.into(),
            },
            original_title: title.clone(),
            title,
            description: (!desc.is_empty()).then_some(desc),
            tags,
            cover_url,
            english_title: None,
            kind: MangaKind::Other(String::new()),
            genres: vec![],
            completed: false,
            credits: vec![],
            chapter_count: None,
        })
    }
    async fn get_chapters(&self, slug: &str) -> SourceResult<Vec<Chapter>> {
        let url = self.url(slug)?;
        let html = self.metadata(url.clone()).await?;
        let mut chapters = self.chapters(&html, slug)?;
        if self.site == Buff && html.contains("load-chapters-trigger") {
            let (id, token) = {
                let doc = Html::parse_document(&html);
                let id = doc
                    .select(&select(".manga[data-id]"))
                    .next()
                    .and_then(|e| e.attr("data-id"))
                    .ok_or("Нет ID")?
                    .parse::<u64>()?;
                let token = doc
                    .select(&select("meta[name=csrf-token]"))
                    .next()
                    .and_then(|e| e.attr("content"))
                    .ok_or("Нет сессии")?
                    .to_owned();
                (id, token)
            };
            let more = crate::network::send(
                self.id().as_str(),
                self.http
                    .post(self.url("/chapters/load")?)
                    .header("Referer", url.as_str())
                    .header("X-Requested-With", "XMLHttpRequest")
                    .header("X-CSRF-TOKEN", token)
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .body(format!("manga_id={id}")),
            )
            .await?
            .error_for_status()?;
            let data: Value = serde_json::from_str(&Self::body(more).await?)?;
            if let Some(rest) = data["content"].as_str().filter(|s| !s.trim().is_empty()) {
                chapters.extend(self.chapters(rest, slug)?)
            }
        }
        Ok(chapters)
    }
    async fn get_pages(&self, ch: &Chapter, tr: &Translation) -> SourceResult<Vec<ChapterPage>> {
        if tr.access.locked() {
            return Err("Закрытая глава".into());
        }
        self.pages(&self.get(self.url(&ch.external_id)?).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_public_metadata_can_use_windows_transport() {
        for path in [
            "/search?q=title&page=1",
            "/manga?genres%5B%5D=2&tags%5B%5D=7709&page=1&sort=updated_at&genres_mode=any",
            "/manga/laki-miya",
            "/manga/laki-miya/",
        ] {
            assert!(public_buff_metadata(
                &Url::parse(&format!("https://mangabuff.ru{path}")).unwrap()
            ));
        }
        for url in [
            "https://mangabuff.ru/manga/laki-miya/1/17",
            "https://mangabuff.ru/login",
            "https://mangabuff.ru/manga?token=x",
            "https://mangabuff.ru/manga?genres%5B%5D=text",
            "https://mangabuff.ru/search?token=1",
            "https://mangabuff.ru/manga/a%2Fb",
            "https://example.org/search",
        ] {
            assert!(!public_buff_metadata(&Url::parse(url).unwrap()));
        }
    }
    #[test]
    fn buff_html() {
        let s = WebSource::new(Buff).unwrap();
        let p=s.cards(r#"<a href="/manga/test" class="cards__item"><div class="cards__img" style="background-image:url('/p.jpg')"></div><div class="cards__name">Тест</div></a>"#,1).unwrap();
        assert_eq!(
            p.results[0].cover_url.as_deref(),
            Some("https://mangabuff.ru/p.jpg")
        );
        assert_eq!(s.chapters(r#"<a class="chapters__item" href="/manga/test/1/7"><div class="chapters__value"><span>7</span></div></a>"#,"test").unwrap()[0].number,"7");
        assert_eq!(
            s.pages(r#"<div class="reader__item"><img data-src="/a.jpg" width="50"></div>"#)
                .unwrap()[0]
                .width,
            Some(50)
        );
    }
    #[test]
    fn com_data() {
        let s = WebSource::new(Com).unwrap();
        let chapters = s
            .chapters(
                r#"window.__DATA__ = {"news_id":100,"chapters":[{"id":34,"title":"Глава 3.5"}]};"#,
                "test",
            )
            .unwrap();
        assert_eq!(chapters[0].external_id, "/reader/100/34");
        assert_eq!(chapters[0].number, "3.5");
        assert_eq!(
            s.pages(r#"window.__DATA__ = {"host":"img.com-x.life","images":["a.jpg"]};"#)
                .unwrap()[0]
                .image_url,
            "https://img.com-x.life/comix/a.jpg"
        );
        assert!(s.pages("verification").is_err());
    }
    #[test]
    fn com_chapter_uses_only_the_advertised_regional_host() {
        let site = WebSource::new(Com).unwrap();
        for (host, regional, expected) in [
            ("img.com-x.life", "rus.com-x.life", "rus.com-x.life"),
            ("img.com-x.life", "rus.com-x.life.example", "img.com-x.life"),
            ("img.com-x.life", "", "img.com-x.life"),
            ("other.com-x.life", "rus.com-x.life", "other.com-x.life"),
        ] {
            let data = serde_json::json!({
                "host": host,
                "host_ru": regional,
                "images": ["34840/1146409/01.jpg?a=1&b=2", "34840/1146409/02.jpg"]
            });
            let pages = site.pages(&format!("window.__DATA__ = {data};")).unwrap();
            assert_eq!(pages.len(), 2);
            assert_eq!(
                pages[0].image_url,
                format!("https://{expected}/comix/34840/1146409/01.jpg?a=1&b=2")
            );
            assert_eq!(pages[1].index, 1);
            assert_eq!(
                pages[1].image_url,
                format!("https://{expected}/comix/34840/1146409/02.jpg")
            );
        }
    }
    #[test]
    fn timeline_readmanga() {
        let src = WebSource::new(Read).unwrap();
        let mut q = Query::default();
        Facet {
            kind: FacetKind::Genre,
            name: "Боевик".into(),
        }
        .cycle(&mut q.facets);
        let batch=src.read_rows(&q,Sort::Updated,r#"{"offset":0,"total":55,"list":[
            {"elementId":{"linkName":"a"},"name":"A","lastUpdate":"2026-12-27T02:01:06Z","category":{"name":"Манхва"},"elements":[{"typeName":"genre","name":"Боевик"}]},
            {"elementId":{"linkName":"b"},"name":"B","lastUpdate":"2026-12-27T02:01:06Z","elements":[{"typeName":"tag","name":"Боевик"}]},
            {"elementId":{"linkName":"c"},"name":"C","elements":[{"typeName":"genre","name":"Боевик"}]}
        ]}"#).unwrap();
        assert_eq!(batch.rows.len(), 1);
        assert!(batch.more);
        assert_eq!(batch.rows[0].0.title, "A");
        assert!(matches!(batch.rows[0].0.kind, Some(MangaKind::Manhwa)));
        assert!(batch.rows[0].1.is_some());
    }
    #[test]
    fn readmanga_data() {
        let s = WebSource::new(Read).unwrap();
        assert_eq!(
            s.cards(
                r#"{"list":[{"name":"Test","elementId":{"linkName":"test"}}]}"#,
                1
            )
            .unwrap()
            .results[0]
                .id
                .external_id,
            "/test"
        );
        let c=s.chapters(r#"<table><tr class="item-row"><td class="item-title" data-num="35"><a class="chapter-link" href="/test/vol1/3.5"></a></td></tr></table>"#,"test").unwrap();
        assert_eq!(c[0].number, "3.5");
        assert_eq!(
            s.pages("rm_h.readerInit([['host/','https://','1.jpg']]);")
                .unwrap()[0]
                .image_url,
            "https://host/1.jpg"
        );
        assert!(s.pages("purchase-form").is_err());
        assert!(s.url("//elsewhere.invalid/").is_err())
    }
    #[tokio::test]
    #[ignore = "queries public provider metadata, no chapter images"]
    async fn lucky_mia_sources() {
        use application::{
            catalog::{Filters, Query, Sort},
            reader::discover,
        };
        let reg = std::sync::Arc::new(crate::registry().unwrap());
        let remanga = reg.get(&SourceId::new("remanga")).unwrap();
        let q = Query::parse("Лаки Мия");
        let seed = remanga
            .search(&q.title, 1)
            .await
            .unwrap()
            .results
            .into_iter()
            .find(|item| item.id.external_id == "lucky-mia")
            .unwrap();
        let start = std::time::Instant::now();
        let book = discover(reg.clone(), &seed, |book| {
            println!("{:?} {:?}", start.elapsed(), book.source_counts)
        })
        .await;
        println!("Final {:?} {:?}", start.elapsed(), book.source_counts);
        assert!(
            book.source_counts
                .iter()
                .any(|(s, count)| s.as_str() == "mangabuff" && *count >= 49)
        );
        for n in ["17", "49"] {
            assert!(book.chapters.iter().any(|e| {
                e.number == n
                    && e.editions
                        .iter()
                        .any(|v| v.chapter.manga_id.source.as_str() == "mangabuff")
            }));
        }
        let buff = reg.get(&SourceId::new("mangabuff")).unwrap();
        let found = q
            .fetch(
                buff.as_ref(),
                &Filters {
                    sort: Sort::Updated,
                    ..Default::default()
                },
                1,
            )
            .await
            .unwrap();
        assert!(
            found
                .results
                .iter()
                .any(|r| r.id.external_id == "/manga/laki-miya")
        );
    }

    #[tokio::test]
    #[ignore = "uses the live MangaBuff catalog"]
    async fn buff_live() {
        let s = WebSource::new(Buff).unwrap();
        assert!(
            !s.catalog(&["Боевик".into()], 1)
                .await
                .unwrap()
                .results
                .is_empty()
        );
        let long = s
            .get_chapters("/manga/vsevedushchii-chitatel")
            .await
            .unwrap();
        assert!(long.len() > 100);
        assert!(long.iter().any(|c| c.number == "1"));
        let entries = s.search("love", 1).await.unwrap();
        assert!(!entries.results.is_empty());
        let ch = s
            .get_chapters("/manga/ya-dam-tebe-stolko-lyubvi-chto-ty-zadohneshsya")
            .await
            .unwrap();
        let first = ch.last().unwrap();
        assert!(
            s.get_pages(first, &first.translations[0])
                .await
                .unwrap()
                .len()
                > 1
        );
    }
}
#[cfg(test)]
mod live_catalog {
    use super::*;
    async fn check(site: Site) -> SourceResult<()> {
        let src = WebSource::new(site)?;
        let hits = src.search("Наруто", 1).await?;
        let hit = hits.results.first().ok_or("Нет результатов")?;
        let chapters = src.get_chapters(&hit.id.external_id).await?;
        let chapter = chapters
            .iter()
            .find(|c| !c.translations[0].access.locked())
            .ok_or("Нет глав")?;
        assert!(
            !src.get_pages(chapter, &chapter.translations[0])
                .await?
                .is_empty()
        );
        Ok(())
    }
    #[tokio::test]
    #[ignore = "needs a reachable public ReadManga catalog"]
    async fn readmanga() -> SourceResult<()> {
        check(Read).await
    }
    #[tokio::test]
    #[ignore = "needs a reachable public Com-X catalog"]
    async fn comx() -> SourceResult<()> {
        check(Com).await
    }
}
