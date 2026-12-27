use image_engine::{ImageError, ImageLoader, ImageRequest, LoaderConfig};

use reqwest::Url;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::time::{sleep, timeout};
use wiremock::{
    Mock, MockServer, Request, Respond, ResponseTemplate,
    matchers::{method, path},
};

#[tokio::test]
async fn load_image_success() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/image"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![1, 2, 3, 4], "image/png"))
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig::default()).unwrap();

    let url = Url::parse(&format!("{}/image", server.uri())).unwrap();

    let image = loader.load(ImageRequest::new(url)).await.unwrap();

    assert_eq!(image.size(), 4);
    assert_eq!(image.content_type, "image/png");
    assert_eq!(image.bytes.as_ref(), &[1, 2, 3, 4]);
}

#[tokio::test]
async fn reject_invalid_content_type() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("Not an image", "text/html"))
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig::default()).unwrap();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    let result = loader.load(request).await;

    assert!(matches!(result, Err(ImageError::InvalidContentType(_))));
}

#[tokio::test]
async fn reject_oversized_image() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![0; 1024], "image/png"))
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig {
        max_image_size: 512,
        ..Default::default()
    })
    .unwrap();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    let result = loader.load(request).await;

    assert!(matches!(
        result,
        Err(ImageError::SizeLimitExceeded { limit: 512 })
    ));
}

#[tokio::test]
async fn reject_empty_image() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(Vec::<u8>::new(), "image/png"))
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig::default()).unwrap();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    assert!(matches!(
        loader.load(request).await,
        Err(ImageError::EmptyBody)
    ));
}

#[tokio::test]
async fn handle_http_error() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig::default()).unwrap();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    assert!(matches!(
        loader.load(request).await,
        Err(ImageError::Http(_))
    ));
}

#[tokio::test]
async fn permit_released_after_failure() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig {
        max_concurrent_downloads: 1,
        ..Default::default()
    })
    .unwrap();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    assert!(loader.load(request).await.is_err());
    assert_eq!(loader.available_permits(), 1);
}

#[test]
fn reject_invalid_configuration() {
    let result = ImageLoader::new(LoaderConfig {
        max_concurrent_downloads: 0,
        ..Default::default()
    });

    assert!(matches!(result, Err(ImageError::InvalidConfig(_))));
}

#[derive(Clone)]
struct ConcurrencyResponder {
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

impl Respond for ConcurrencyResponder {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;

        self.peak.fetch_max(active, Ordering::SeqCst);

        std::thread::sleep(Duration::from_millis(100));

        self.active.fetch_sub(1, Ordering::SeqCst);

        ResponseTemplate::new(200).set_body_raw(vec![1, 2, 3], "image/png")
    }
}
#[tokio::test]
async fn concurrent_downloads_are_limited() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_millis(500)),
        )
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig {
        max_concurrent_downloads: 2,
        ..Default::default()
    })
    .unwrap();

    let url = Url::parse(&server.uri()).unwrap();

    let mut tasks = tokio::task::JoinSet::new();

    for _ in 0..6 {
        let loader = loader.clone();
        let request = ImageRequest::new(url.clone());

        tasks.spawn(async move { loader.load(request).await });
    }

    timeout(Duration::from_secs(2), async {
        while loader.available_permits() != 0 {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    assert_eq!(loader.available_permits(), 0);

    let mut completed = 0;

    while let Some(result) = tasks.join_next().await {
        result.unwrap().unwrap();
        completed += 1;
    }

    assert_eq!(completed, 6);
    assert_eq!(loader.available_permits(), 2);
}
#[tokio::test]
async fn cancellation_releases_permit() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig {
        max_concurrent_downloads: 1,
        ..Default::default()
    })
    .unwrap();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    let task = {
        let loader = loader.clone();

        tokio::spawn(async move { loader.load(request).await })
    };

    timeout(Duration::from_secs(2), async {
        while loader.available_permits() != 0 {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    task.abort();

    let error = task.await.unwrap_err();

    assert!(error.is_cancelled());
    assert_eq!(loader.available_permits(), 1);
}
#[tokio::test]
async fn timeout_releases_permit() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_secs(2)),
        )
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig {
        max_concurrent_downloads: 1,
        request_timeout: Duration::from_millis(100),
        ..Default::default()
    })
    .unwrap();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    let result = loader.load(request).await;

    assert!(matches!(
        result,
        Err(ImageError::Http(error)) if error.is_timeout()
    ));

    assert_eq!(loader.available_permits(), 1);
}
#[tokio::test]
async fn custom_headers_are_forwarded() {
    use reqwest::header::{HeaderMap, HeaderValue, REFERER};
    use wiremock::matchers::header;

    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(header("referer", "https://mangalib.me/"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![1, 2, 3], "image/png"))
        .expect(1)
        .mount(&server)
        .await;

    let loader = ImageLoader::new(LoaderConfig::default()).unwrap();

    let mut headers = HeaderMap::new();

    headers.insert(REFERER, HeaderValue::from_static("https://mangalib.me/"));

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap()).with_headers(headers);

    assert!(loader.load(request).await.is_ok());
}

#[tokio::test]
async fn binary_cover_requires_recognizable_image() {
    let server = MockServer::start().await;
    let mut webp = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(1, 1)
        .write_to(&mut webp, image::ImageFormat::WebP)
        .unwrap();
    for (route, bytes) in [
        ("/cover", webp.into_inner()),
        ("/error", b"<html>blocked</html>".to_vec()),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(bytes, "application/octet-stream"),
            )
            .mount(&server)
            .await;
    }
    let loader = ImageLoader::new(LoaderConfig::default()).unwrap();
    let request = |path| ImageRequest::new(Url::parse(&format!("{}{path}", server.uri())).unwrap());
    assert_eq!(
        loader.load(request("/cover")).await.unwrap().content_type,
        "image/webp"
    );
    assert!(matches!(
        loader.load(request("/error")).await,
        Err(ImageError::InvalidContentType(_))
    ));
}
