use std::time::Duration;
use tokio::time::{sleep, timeout};
use image_engine::{DeduplicatingLoader, ImageLoader, ImageRequest, LoaderConfig};

use reqwest::{
    Url,
    header::{HeaderMap, HeaderValue, REFERER},
};

use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

fn create_loader() -> DeduplicatingLoader {
    DeduplicatingLoader::new(ImageLoader::new(LoaderConfig::default()).unwrap())
}

#[tokio::test]
async fn identical_requests_are_deduplicated() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_millis(100)),
        )
        .expect(1)
        .mount(&server)
        .await;

    let loader = create_loader();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    let (a, b, c) = tokio::join!(
        loader.load(request.clone()),
        loader.load(request.clone()),
        loader.load(request),
    );

    let a = a.unwrap();
    let b = b.unwrap();
    let c = c.unwrap();

    assert_eq!(a.bytes, b.bytes);
    assert_eq!(b.bytes, c.bytes);

    assert_eq!(a.bytes.as_ptr(), b.bytes.as_ptr());
    assert_eq!(b.bytes.as_ptr(), c.bytes.as_ptr());

    assert_eq!(loader.pending_count(), 0);

    server.verify().await;
}

#[tokio::test]
async fn different_headers_are_not_deduplicated() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_millis(100)),
        )
        .expect(2)
        .mount(&server)
        .await;

    let loader = create_loader();

    let url = Url::parse(&server.uri()).unwrap();

    let mut headers = HeaderMap::new();

    headers.insert(REFERER, HeaderValue::from_static("https://example.com/"));

    let first = ImageRequest::new(url.clone());

    let second = ImageRequest::new(url).with_headers(headers);

    let (a, b) = tokio::join!(loader.load(first), loader.load(second),);

    assert!(a.is_ok());
    assert!(b.is_ok());

    server.verify().await;
}

#[tokio::test]
async fn completed_requests_are_not_cached() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![1, 2, 3], "image/png"))
        .expect(2)
        .mount(&server)
        .await;

    let loader = create_loader();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    loader.load(request.clone()).await.unwrap();
    loader.load(request).await.unwrap();

    assert_eq!(loader.pending_count(), 0);

    server.verify().await;
}

#[tokio::test]
async fn errors_are_shared_between_consumers() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500).set_delay(Duration::from_millis(100)))
        .expect(1)
        .mount(&server)
        .await;

    let loader = create_loader();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    let (a, b) = tokio::join!(loader.load(request.clone()), loader.load(request),);

    let a = a.unwrap_err();
    let b = b.unwrap_err();

    assert!(std::sync::Arc::ptr_eq(&a, &b));
    assert_eq!(loader.pending_count(), 0);

    server.verify().await;
}

#[tokio::test]
async fn failed_request_can_be_retried() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .expect(2)
        .mount(&server)
        .await;

    let loader = create_loader();

    let request = ImageRequest::new(Url::parse(&server.uri()).unwrap());

    assert!(loader.load(request.clone()).await.is_err());
    assert!(loader.load(request).await.is_err());

    assert_eq!(loader.pending_count(), 0);

    server.verify().await;
}

#[tokio::test]
async fn cancelling_one_consumer_preserves_download() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_millis(500)),
        )
        .expect(1)
        .mount(&server)
        .await;

    let transport = ImageLoader::new(LoaderConfig {
        max_concurrent_downloads: 1,
        ..Default::default()
    }).unwrap();

    let loader = DeduplicatingLoader::new(transport.clone());

    let request = ImageRequest::new(
        Url::parse(&server.uri()).unwrap(),
    );

    let mut first = Box::pin(loader.load(request.clone()));
    let mut second = Box::pin(loader.load(request));

    tokio::select! {
        biased;

        _ = &mut first => panic!("Unexpected completion"),
        _ = &mut second => panic!("Unexpected completion"),
        _ = sleep(Duration::from_millis(50)) => {}
    }

    assert_eq!(loader.pending_count(), 1);
    assert_eq!(transport.available_permits(), 0);

    drop(first);

    assert_eq!(loader.pending_count(), 1);
    assert_eq!(transport.available_permits(), 0);

    let result = second.await.unwrap();

    assert_eq!(result.bytes.as_ref(), &[1, 2, 3]);
    assert_eq!(transport.available_permits(), 1);
    assert_eq!(loader.pending_count(), 0);

    server.verify().await;
}
#[tokio::test]
async fn cancelling_all_consumers_releases_resources() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&server)
        .await;

    let transport = ImageLoader::new(LoaderConfig {
        max_concurrent_downloads: 1,
        ..Default::default()
    }).unwrap();

    let loader = DeduplicatingLoader::new(transport.clone());

    let request = ImageRequest::new(
        Url::parse(&server.uri()).unwrap(),
    );

    let mut first = Box::pin(loader.load(request.clone()));
    let mut second = Box::pin(loader.load(request));

    tokio::select! {
        biased;

        _ = &mut first => panic!("Unexpected completion"),
        _ = &mut second => panic!("Unexpected completion"),
        _ = sleep(Duration::from_millis(50)) => {}
    }

    assert_eq!(loader.pending_count(), 1);
    assert_eq!(transport.available_permits(), 0);

    drop(first);

    assert_eq!(transport.available_permits(), 0);

    drop(second);

    assert_eq!(loader.pending_count(), 0);
    assert_eq!(transport.available_permits(), 1);
}
#[tokio::test]
async fn consumer_timeout_does_not_cancel_other_consumer() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png")
                .set_delay(Duration::from_millis(500)),
        )
        .expect(1)
        .mount(&server)
        .await;

    let loader = create_loader();

    let request = ImageRequest::new(
        Url::parse(&server.uri()).unwrap(),
    );

    let (first, second) = tokio::join!(
        timeout(
            Duration::from_millis(50),
            loader.load(request.clone()),
        ),
        loader.load(request),
    );

    assert!(first.is_err());
    assert!(second.is_ok());
    assert_eq!(loader.pending_count(), 0);

    server.verify().await;
}