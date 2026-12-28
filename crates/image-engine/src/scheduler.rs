use crate::{
    CachedImageLoader, DeduplicatingLoader, ImageLoader, ImageRequest, ImageResult, MemoryCache,
    cache::disk::Disk, decoder,
};
use image::RgbaImage;
use reqwest::header::REFERER;
use std::{path::PathBuf, sync::Arc};
use tokio::{sync::Semaphore, task::spawn_blocking};

#[derive(Clone, Copy, PartialEq)]
pub enum Priority {
    Page,
    Neighbor,
    Account,
    Cover,
    Prefetch,
}

#[derive(Clone)]
pub struct PageSource {
    file: FileData,
    pub dimensions: (u32, u32),
}

impl PageSource {
    pub fn original(&self) -> &[u8] {
        &self.file.bytes
    }
    pub fn local(data: Vec<u8>) -> Result<Self, String> {
        let dimensions = decoder::dimensions(&data)?;
        Ok(Self {
            dimensions,
            file: FileData {
                bytes: data.into(),
                req: ImageRequest::new("file:///local".parse().unwrap()),
                referer: "",
                disk: None,
                fresh: false,
            },
        })
    }
}

#[derive(Clone)]
struct FileData {
    bytes: bytes::Bytes,
    req: ImageRequest,
    referer: &'static str,
    disk: Option<Arc<Disk>>,
    fresh: bool,
}

// MangaLib's public imageServers list identifies this host as "secondary".
// Never forward signed URLs or credentials when switching CDNs.
fn secondary_page(request: &ImageRequest, status: reqwest::StatusCode) -> Option<ImageRequest> {
    let url = &request.url;
    if !status.is_server_error()
        || request.headers.get(REFERER)? != "https://mangalib.me/"
        || !url.as_str().starts_with("https://img3.cdnlibs.org/manga/")
        || !url.path().contains("/chapters/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let mut other = ImageRequest::new(url.clone());
    other.url.set_host(Some("img3.cdnrulib.link")).ok()?;
    other
        .headers
        .insert(REFERER, request.headers.get(REFERER)?.clone());
    Some(other)
}

fn account_page_error(error: &crate::ImageError) -> &'static str {
    let crate::ImageError::Http(http) = error else {
        return "Ошибка ответа";
    };
    match http.status().map(|status| status.as_u16()) {
        Some(401) => "Нужен вход",
        Some(403) => "Доступ ограничен",
        Some(404 | 410) => "Страница не найдена",
        Some(429) => "Лимит запросов",
        Some(500..=599) => "Сайт не отвечает",
        None => "Ошибка сети",
        _ => "Ошибка ответа",
    }
}

pub struct ImageEngine {
    loader: CachedImageLoader,
    disk: Option<Arc<Disk>>,
    background: Semaphore,
    decode_slot: Arc<Semaphore>,
}
impl ImageEngine {
    pub fn new(dir: Option<PathBuf>) -> ImageResult<Self> {
        Self::with_routes(dir, vec![], 32)
    }
    pub fn with_routes(
        dir: Option<PathBuf>,
        routes: Vec<(String, String)>,
        cache_mib: u64,
    ) -> ImageResult<Self> {
        let loader = CachedImageLoader::new(
            DeduplicatingLoader::new(ImageLoader::new(Default::default())?.with_routes(routes)?),
            MemoryCache::new(crate::MemoryCacheConfig {
                max_capacity_bytes: cache_mib.clamp(8, 64) << 20,
                ..Default::default()
            }),
        );
        Ok(Self {
            loader,
            disk: dir.map(|p| Arc::new(Disk::new(p, 256 << 20))),
            background: Semaphore::new(3),
            decode_slot: Arc::new(Semaphore::new(1)),
        })
    }
    pub async fn load(
        &self,
        url: &str,
        referer: &'static str,
        width: u32,
        priority: Priority,
    ) -> Result<Option<RgbaImage>, String> {
        self.load_with(url, referer, width, priority, |image| image)
            .await
    }

    /// Keep the permit until the last transient image buffer has been released.
    /// Dropping the async caller cannot cancel work already running on the blocking pool.
    pub async fn load_with<T: Send + 'static>(
        &self,
        url: &str,
        referer: &'static str,
        width: u32,
        priority: Priority,
        convert: impl FnOnce(RgbaImage) -> T + Send + 'static,
    ) -> Result<Option<T>, String> {
        let (file, _background) = self.fetch(url, referer, priority).await?;
        if priority == Priority::Prefetch {
            return Ok(None);
        }
        self.convert(file, move |bytes| {
            decoder::decode(bytes, Some(width)).map(convert)
        })
        .await
        .map(Some)
    }

    pub async fn page_source(
        &self,
        url: &str,
        referer: &'static str,
        priority: Priority,
    ) -> Result<PageSource, String> {
        let (file, _background) = self.fetch(url, referer, priority).await?;
        let bytes = file.bytes.clone();
        let dimensions = spawn_blocking(move || decoder::dimensions(&bytes))
            .await
            .map_err(|_| "Не удалось прочитать размер страницы")?;
        if dimensions.is_err() {
            self.loader.cache().invalidate(&file.req);
            if let Some(disk) = file.disk.clone() {
                let url = file.req.url.to_string();
                let _ = spawn_blocking(move || disk.remove(&url, referer)).await;
            }
        }
        Ok(PageSource {
            file,
            dimensions: dimensions?,
        })
    }

    pub async fn decode_page<T: Send + 'static>(
        &self,
        page: PageSource,
        convert: impl FnOnce(RgbaImage) -> T + Send + 'static,
    ) -> Result<T, String> {
        self.convert(page.file, move |bytes| {
            decoder::decode(bytes, None).map(convert)
        })
        .await
    }

    pub async fn decode_strips<T: Send + 'static>(
        &self,
        page: PageSource,
        convert: impl FnMut(RgbaImage) -> T + Send + 'static,
    ) -> Result<Vec<T>, String> {
        self.convert(page.file, move |bytes| decoder::strips(bytes, convert))
            .await
    }

    async fn fetch(
        &self,
        url: &str,
        referer: &'static str,
        priority: Priority,
    ) -> Result<(FileData, Option<tokio::sync::SemaphorePermit<'_>>), String> {
        let background = if priority != Priority::Page {
            Some(self.background.acquire().await.unwrap())
        } else {
            None
        };
        let mut req = ImageRequest::new(url.parse().map_err(|_| "Некорректная ссылка")?);
        if !referer.is_empty() {
            req.headers.insert(
                REFERER,
                referer.parse().map_err(|_| "Некорректный источник")?,
            );
        }
        let disk = self
            .disk
            .clone()
            .filter(|_| !matches!(priority, Priority::Cover | Priority::Account));
        let mut on_disk = false;
        let cached = if priority == Priority::Account {
            Some(
                self.loader
                    .uncached(req.clone())
                    .await
                    .map_err(|error| account_page_error(&error))?
                    .bytes,
            )
        } else if let Some(img) = self.loader.cache().get(&req) {
            Some(img.bytes)
        } else if let Some(d) = disk.clone() {
            let url = req.url.to_string();
            let hit = spawn_blocking(move || d.read(&url, referer))
                .await
                .unwrap_or(None);
            on_disk = hit.is_some();
            hit
        } else {
            None
        };
        let fresh = !on_disk;
        let bytes = if let Some(data) = cached {
            data
        } else {
            match self.loader.load(req.clone()).await {
                Ok(data) => data.bytes,
                Err(error) => {
                    let fallback = match error.as_ref() {
                        crate::ImageError::Http(http) => {
                            http.status().and_then(|code| secondary_page(&req, code))
                        }
                        _ => None,
                    }
                    .ok_or("Не удалось загрузить страницу")?;
                    let data = self
                        .loader
                        .uncached(fallback)
                        .await
                        .map_err(|_| "Не удалось загрузить страницу")?;
                    self.loader.cache().insert(&req, data.clone());
                    data.bytes
                }
            }
        };
        Ok((
            FileData {
                bytes,
                req,
                referer,
                disk,
                fresh,
            },
            background,
        ))
    }

    async fn convert<T: Send + 'static>(
        &self,
        file: FileData,
        convert: impl FnOnce(&[u8]) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let FileData {
            bytes,
            req,
            referer,
            disk,
            fresh,
        } = file;
        let permit = self.decode_slot.clone().acquire_owned().await.unwrap();
        let url = req.url.to_string();
        let result = spawn_blocking(move || {
            let _slot = permit;
            let result = convert(&bytes);
            if let Some(d) = disk {
                if result.is_err() {
                    d.remove(&url, referer)
                } else if fresh {
                    let _ = d.write(&url, referer, &bytes);
                }
            }
            result
        })
        .await
        .map_err(|_| "Ошибка декодирования")?;
        if result.is_err() {
            self.loader.cache().invalidate(&req)
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, time::Duration};

    #[test]
    fn mangalib_secondary_is_only_for_public_chapter_server_failures() {
        use reqwest::{StatusCode, header::AUTHORIZATION};
        let mut req = ImageRequest::new(
            "https://img3.cdnlibs.org/manga/title/chapters/2/8.jpg"
                .parse()
                .unwrap(),
        );
        req.headers
            .insert(REFERER, "https://mangalib.me/".parse().unwrap());
        req.headers
            .insert(AUTHORIZATION, "not-forwarded".parse().unwrap());
        let down = StatusCode::SERVICE_UNAVAILABLE;
        let alternate = secondary_page(&req, down).unwrap();
        assert_eq!(
            alternate.url.as_str(),
            "https://img3.cdnrulib.link/manga/title/chapters/2/8.jpg"
        );
        assert!(!alternate.headers.contains_key(AUTHORIZATION));
        assert!(secondary_page(&req, StatusCode::FORBIDDEN).is_none());
        assert!(secondary_page(&req, StatusCode::TOO_MANY_REQUESTS).is_none());
        req.url.set_query(Some("token=private"));
        assert!(secondary_page(&req, down).is_none());
        req.url.set_query(None);
        req.headers.remove(REFERER);
        assert!(secondary_page(&req, down).is_none());
    }

    #[tokio::test]
    async fn account_page_distinguishes_denial_from_transport_errors() {
        use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

        let server = MockServer::start().await;
        let engine = ImageEngine::new(None).unwrap();
        let url = server.uri();
        for (code, expected) in [(403, "Доступ ограничен"), (503, "Сайт не отвечает")]
        {
            Mock::given(method("GET"))
                .respond_with(ResponseTemplate::new(code))
                .mount(&server)
                .await;
            let result = engine.page_source(&url, "", Priority::Account).await;
            assert_eq!(result.err().as_deref(), Some(expected));
            server.reset().await;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let result = engine.page_source(&url, "", Priority::Account).await;
        assert_eq!(result.err().as_deref(), Some("Ошибка сети"));
    }

    #[tokio::test]
    async fn cancellation_keeps_slot_until_tiles_finish() {
        let engine = Arc::new(ImageEngine::new(None).unwrap());
        let img = RgbaImage::new(50, 128);
        let mut bytes = Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let url = "https://example.invalid/page";
        let req = ImageRequest::new(url.parse().unwrap());
        engine.loader.cache().insert(
            &req,
            crate::ImageData {
                bytes: bytes.into_inner().into(),
                content_type: "image/png".into(),
            },
        );
        let (start, started) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let cloned = engine.clone();
        let run = tokio::spawn(async move {
            cloned
                .load_with(url, "", 400, Priority::Page, move |_| {
                    start.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(3)).unwrap();
                })
                .await
        });
        started.await.unwrap();
        run.abort();
        assert!(run.await.is_err());
        assert_eq!(engine.decode_slot.available_permits(), 0);
        release.send(()).unwrap();
        assert!(
            engine
                .load(url, "", 400, Priority::Page)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(engine.decode_slot.available_permits(), 1);
    }
}
