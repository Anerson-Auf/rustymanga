uniffi::setup_scaffolding!();

#[cfg(target_os = "android")]
mod tls {
    use jni::{
        EnvUnowned,
        errors::ThrowRuntimeExAndDefault,
        jni_mangle,
        objects::{JClass, JObject},
    };

    #[jni_mangle("dev.rustymanga.MangaApp")]
    pub fn initializeTls<'a>(mut env: EnvUnowned<'a>, _class: JClass<'a>, context: JObject<'a>) {
        env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
            .resolve::<ThrowRuntimeExAndDefault>();
    }
}
use application::{
    SourceRegistry,
    catalog::{Facet, FacetFilter, FacetKind, Filters, Query, Sort, kind_label},
    reader::{self, Book, Bookmark, Library},
    storage::Store,
    timeline,
};
use domain::{
    MangaId, MangaKind, SearchResult, SourceId,
    manga::{Credit, Role},
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

mod editions;
mod interests;
mod library;
mod sync;
#[cfg(test)]
mod tests;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum Failure {
    #[error("Не удалось загрузить данные. Проверьте подключение.")]
    Network,
    #[error("Нет доступного перевода. Попробуйте другой источник или откройте главу на сайте.")]
    Unavailable,
    #[error("Не удалось сохранить библиотеку. Проверьте свободное место.")]
    Storage,
}

#[derive(Clone, uniffi::Record)]
pub struct Title {
    pub site: String,
    pub slug: String,
    pub name: String,
    pub english: Option<String>,
    pub cover: Option<String>,
    pub referer: String,
    pub kind: Option<String>,
    pub year: Option<i32>,
    pub original: Option<String>,
}
impl Title {
    fn from_item(item: SearchResult, registry: &SourceRegistry) -> Self {
        let referer = registry.get(&item.id.source).map_or("", |s| s.referer());
        Self {
            site: item.id.source.as_str().into(),
            slug: item.id.external_id,
            name: item.title,
            english: item.english_title,
            cover: item.cover_url,
            referer: referer.into(),
            kind: item.kind.as_ref().map(|k| kind_label(k).to_string()),
            year: item.year.map(|v| v as i32),
            original: item.original_title,
        }
    }
    fn item(&self) -> SearchResult {
        SearchResult {
            id: MangaId {
                source: SourceId::new(&self.site),
                external_id: self.slug.clone(),
            },
            title: self.name.clone(),
            english_title: self.english.clone(),
            cover_url: self.cover.clone(),
            original_title: self.original.clone(),
            rating: None,
            year: self.year.map(|v| v as u32),
            kind: self.kind.as_deref().map(|v| match v {
                "Манга" => MangaKind::Manga,
                "Манхва" => MangaKind::Manhwa,
                "Маньхуа" => MangaKind::Manhua,
                "Новелла" => MangaKind::Novel,
                other => MangaKind::Other(other.into()),
            }),
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct Byline {
    pub site: String,
    pub role: String,
    pub id: i64,
    pub name: String,
}
impl Byline {
    fn credit(self) -> Result<(SourceId, Credit), Failure> {
        let role = [
            Role::Author,
            Role::Artist,
            Role::AuthorArtist,
            Role::Publisher,
            Role::Team,
        ]
        .into_iter()
        .find(|r| r.label() == self.role)
        .ok_or(Failure::Unavailable)?;
        Ok((
            SourceId::new(self.site),
            Credit {
                role,
                id: self.id as u64,
                name: self.name,
            },
        ))
    }
}
#[derive(uniffi::Record)]
pub struct Details {
    pub description: String,
    pub original: String,
    pub tags: Vec<String>,
    pub completed: bool,
    pub genres: Vec<String>,
    pub credits: Vec<Byline>,
}
#[derive(uniffi::Record)]
pub struct CatalogTerm {
    pub name: String,
    pub tag: bool,
}

#[derive(uniffi::Record)]
pub struct CatalogOption {
    pub term: CatalogTerm,
    pub sites: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct CatalogChoice {
    pub term: CatalogTerm,
    pub excluded: bool,
}

impl From<CatalogChoice> for FacetFilter {
    fn from(choice: CatalogChoice) -> Self {
        Self {
            facet: Facet {
                name: choice.term.name,
                kind: if choice.term.tag {
                    FacetKind::Tag
                } else {
                    FacetKind::Genre
                },
            },
            excluded: choice.excluded,
        }
    }
}

#[derive(uniffi::Record)]
pub struct CatalogFilters {
    pub sort: i32,
    pub hidden: Vec<String>,
    pub choices: Vec<CatalogChoice>,
}

impl CatalogFilters {
    fn request(self, text: &str) -> (Query, Filters) {
        let mut query = Query::parse(text);
        query.facets = self.choices.into_iter().map(Into::into).collect();
        let filters = Filters {
            sort: match self.sort {
                1 => Sort::Updated,
                2 => Sort::Rating,
                3 => Sort::Newest,
                _ => Sort::Popular,
            },
            hidden: self.hidden,
        };
        (query, filters)
    }
}

#[derive(uniffi::Record)]
pub struct CatalogBatch {
    pub titles: Vec<Title>,
    pub more: bool,
    pub skipped: std::collections::HashMap<String, Vec<String>>,
    pub failed: Vec<String>,
}

#[derive(uniffi::Object)]
pub struct CatalogFeed {
    registry: Arc<SourceRegistry>,
    feed: tokio::sync::Mutex<timeline::Feed>,
}

#[uniffi::export(async_runtime = "tokio")]
impl CatalogFeed {
    pub async fn next(&self) -> CatalogBatch {
        let batch = self.feed.lock().await.next(6).await;
        CatalogBatch {
            titles: batch
                .results
                .into_iter()
                .map(|item| Title::from_item(item, &self.registry))
                .collect(),
            more: batch.more,
            skipped: batch.skipped,
            failed: batch.failed,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Results {
    pub titles: Vec<Title>,
    pub more: bool,
}
#[derive(uniffi::Object)]
pub struct Mobile {
    root: std::path::PathBuf,
    sync_lock: Mutex<()>,
    registry: Arc<SourceRegistry>,
    library: Mutex<(Store, Library)>,
}
#[uniffi::export]
impl Mobile {
    #[uniffi::constructor]
    pub fn new(directory: String) -> Result<Arc<Self>, Failure> {
        let mut registry = sources::registry().map_err(|_| Failure::Network)?;
        // AndroidCAStore used by rustls does not include app network security overrides.
        registry.register(
            sources::remanga::ReMangaSource::with_api_root(include_bytes!(
                "../../app/src/main/res/raw/globalsign_r46.pem"
            ))
            .map_err(|_| Failure::Network)?,
        );
        Ok(Arc::new(Self {
            root: Path::new(&directory).join("links"),
            sync_lock: Mutex::new(()),
            registry: Arc::new(registry),
            library: Mutex::new(Store::open(Path::new(&directory)).map_err(|_| Failure::Storage)?),
        }))
    }
    pub fn source_status(&self, site: String) -> String {
        sources::network::status(&site)
    }

    pub fn sites(&self) -> Vec<String> {
        let mut ids = self
            .registry
            .iter()
            .map(|s| s.id().as_str().to_owned())
            .collect::<Vec<_>>();
        ids.sort();
        ids
    }
}
#[uniffi::export(async_runtime = "tokio")]
impl Mobile {
    pub async fn catalog_terms(&self) -> Vec<CatalogOption> {
        timeline::terms(&self.registry)
            .await
            .into_iter()
            .map(|(facet, sites)| CatalogOption {
                term: CatalogTerm {
                    name: facet.name,
                    tag: facet.kind == FacetKind::Tag,
                },
                sites,
            })
            .collect()
    }

    pub async fn catalog_feed(
        &self,
        text: String,
        options: CatalogFilters,
        flexible: bool,
    ) -> Arc<CatalogFeed> {
        let (query, filters) = options.request(&text);
        Arc::new(CatalogFeed {
            registry: Arc::clone(&self.registry),
            feed: tokio::sync::Mutex::new(timeline::Feed::new(
                &self.registry,
                query,
                filters,
                flexible,
            )),
        })
    }

    pub async fn search(
        &self,
        site: String,
        text: String,
        by: Option<Byline>,
        options: CatalogFilters,
        page: i32,
    ) -> Result<Results, Failure> {
        let source = self
            .registry
            .get(&SourceId::new(site))
            .ok_or(Failure::Unavailable)?;
        let (mut query, filters) = options.request(&text);
        query.credit = by.map(Byline::credit).transpose()?;
        if !query.supported(source.as_ref(), &filters) {
            return Ok(Results {
                titles: vec![],
                more: false,
            });
        }
        let result = query
            .fetch(source.as_ref(), &filters, page as u32)
            .await
            .map_err(|_| Failure::Network)?;
        Ok(Results {
            titles: result
                .results
                .into_iter()
                .map(|v| Title::from_item(v, &self.registry))
                .collect(),
            more: result.has_next,
        })
    }

    pub async fn available_chapters(&self, title: Title) -> Result<i32, Failure> {
        let source = self
            .registry
            .get(&SourceId::new(title.site))
            .ok_or(Failure::Unavailable)?;
        let rows = source
            .get_chapters(&title.slug)
            .await
            .map_err(|_| Failure::Network)?;
        Ok(reader::merge(rows)
            .iter()
            .filter(|row| row.accessible())
            .count() as i32)
    }

    pub async fn details(&self, title: Title) -> Result<Details, Failure> {
        let s = self
            .registry
            .get(&SourceId::new(&title.site))
            .ok_or(Failure::Unavailable)?;
        let info = s
            .get_info(&title.slug)
            .await
            .map_err(|_| Failure::Network)?;
        Ok(Details {
            completed: info.completed,
            original: info.original_title,
            tags: info.tags.into_iter().map(|v| v.name).collect(),
            description: info.description.unwrap_or_default(),
            genres: info.genres.into_iter().map(|v| v.name).collect(),
            credits: info
                .credits
                .into_iter()
                .map(|v| Byline {
                    site: title.site.clone(),
                    name: v.name,
                    id: v.id as i64,
                    role: v.role.label().into(),
                })
                .collect(),
        })
    }

    pub async fn discover(&self, title: Title, listener: Box<dyn Preview>) -> Arc<Volume> {
        self.discover_editions(title, Vec::new(), listener).await
    }

    pub async fn discover_editions(
        &self,
        title: Title,
        editions: Vec<Title>,
        listener: Box<dyn Preview>,
    ) -> Arc<Volume> {
        let item = title.item();
        let candidates: Vec<_> = editions.iter().map(|t| t.item().id).collect();
        let plan = self
            .library
            .lock()
            .map(|state| state.1.edition_plan(&item.id, &candidates))
            .unwrap_or_default();
        let book = reader::collect_sources(self.registry.clone(), &item, None, &plan, |book| {
            listener.update(Arc::new(Volume {
                book,
                title: title.clone(),
            }))
        })
        .await;
        Arc::new(Volume { book, title })
    }
}

#[uniffi::export(callback_interface)]
pub trait Preview: Send + Sync {
    fn update(&self, volume: Arc<Volume>);
}
#[derive(uniffi::Object)]
pub struct Volume {
    book: Book,
    title: Title,
}
#[derive(uniffi::Record)]
pub struct Choice {
    pub index: i32,
    pub site: String,
    pub label: String,
    pub locked: bool,
    pub paid: bool,
    pub opens_at: Option<i64>,
    pub link: Option<String>,
}
#[derive(uniffi::Record)]
pub struct Row {
    pub index: i32,
    pub number: String,
    pub volume: Option<String>,
    pub choices: Vec<Choice>,
    pub heading: Option<String>,
}
#[derive(uniffi::Record)]
pub struct Pages {
    pub urls: Vec<String>,
    pub referer: String,
    pub edition: i32,
}
#[uniffi::export]
impl Volume {
    pub fn import_pages(
        &self,
        index: i32,
        edition: i32,
        location: String,
        images: Vec<String>,
    ) -> Result<Pages, Failure> {
        let version = self
            .book
            .chapters
            .get(index as usize)
            .and_then(|row| row.editions.get(edition as usize))
            .ok_or(Failure::Unavailable)?;
        let request = sources::AccountChapter::new(version.clone()).ok_or(Failure::Unavailable)?;
        let location = location.parse().map_err(|_| Failure::Unavailable)?;
        if !request.browser_match(&location) {
            return Err(Failure::Unavailable);
        }
        let pages = request.browser_pages(&images).ok_or(Failure::Unavailable)?;
        Ok(Pages {
            urls: pages.into_iter().map(|p| p.image_url).collect(),
            referer: format!("{}/", request.page.origin().ascii_serialization()),
            edition,
        })
    }

    pub fn split_parents(&self) -> std::collections::HashMap<i32, i32> {
        self.book
            .split_parents()
            .into_iter()
            .map(|(part, whole)| (part as i32, whole as i32))
            .collect()
    }

    pub fn rows(&self) -> Vec<Row> {
        self.book
            .chapters
            .iter()
            .enumerate()
            .map(|(i, e)| Row {
                index: i as i32,
                number: e.number.clone(),
                heading: e.editions.iter().find_map(|v| v.chapter.title.clone()),
                volume: e.volume.clone(),
                choices: e
                    .choices()
                    .map(|(j, v)| Choice {
                        index: j as i32,
                        site: v.chapter.manga_id.source.as_str().into(),
                        label: v.label(),
                        locked: v.translation.access.locked(),
                        paid: v.translation.access.paid(),
                        opens_at: v.translation.access.opens_at(),
                        link: sources::AccountChapter::new(v.clone()).map(|a| a.page.to_string()),
                    })
                    .collect(),
            })
            .collect()
    }
    pub fn unavailable(&self) -> Vec<String> {
        self.book
            .unavailable
            .iter()
            .map(|v| v.as_str().to_owned())
            .collect()
    }
}
#[uniffi::export(async_runtime = "tokio")]
impl Mobile {
    pub async fn chapter(
        &self,
        volume: Arc<Volume>,
        index: i32,
        manual: Option<i32>,
    ) -> Result<Pages, Failure> {
        let entry = volume
            .book
            .chapters
            .get(index as usize)
            .ok_or(Failure::Unavailable)?;
        let pref = self
            .library
            .lock()
            .map_err(|_| Failure::Storage)?
            .1
            .find(&volume.title.item().id)
            .and_then(|m| m.preferred.clone());
        let pages = reader::resolve(
            &self.registry,
            entry,
            pref.as_ref(),
            manual.map(|v| v as usize),
        )
        .await
        .map_err(|_| Failure::Unavailable)?;
        Ok(Pages {
            edition: pages.edition as i32,
            referer: pages.referer.into(),
            urls: pages.pages.into_iter().map(|v| v.image_url).collect(),
        })
    }
}
