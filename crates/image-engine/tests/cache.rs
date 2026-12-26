use std::time::Duration;

use bytes::Bytes;

use image_engine::{
    CachedImageLoader,
    DeduplicatingLoader,
    ImageData,
    ImageLoader,
    ImageRequest,
    LoaderConfig,
    MemoryCache,
    MemoryCacheConfig,
};

use reqwest::{
    Url,
    header::{HeaderMap, HeaderValue, REFERER},
};

use wiremock::{
    Mock,
    MockServer,
    ResponseTemplate,
    matchers::method,
};

fn request(path: &str) -> ImageRequest {
    ImageRequest::new(
        Url::parse(
            &format!("https://example.com/{path}")
        ).unwrap()
    )
}

fn image(size: usize) -> ImageData {
    ImageData {
        bytes: Bytes::from(vec![0; size]),
        content_type: "image/png".into(),
    }
}

fn create_cache(capacity: u64) -> MemoryCache {
    MemoryCache::new(MemoryCacheConfig {
        max_capacity_bytes: capacity,
        ..Default::default()
    })
}

#[test]
fn cache_miss() {
    let cache = create_cache(1024);

    assert!(cache.get(&request("missing")).is_none());
}

#[test]
fn cache_hit() {
    let cache = create_cache(1024);
    let request = request("image");
    let original = image(128);

    cache.insert(&request, original.clone());

    let cached = cache.get(&request).unwrap();

    assert_eq!(cached.size(), 128);
    assert_eq!(
        cached.bytes.as_ptr(),
        original.bytes.as_ptr(),
    );
}

#[test]
fn cache_respects_capacity() {
    let cache = create_cache(1024);

    for index in 0..20 {
        cache.insert(
            &request(&index.to_string()),
            image(256),
        );
    }

    let stats = cache.stats();

    assert!(stats.weighted_size <= 1024);
    assert!(stats.entry_count <= 4);
}

#[test]
fn oversized_image_is_not_cached() {
    let cache = create_cache(1024);
    let request = request("large");

    cache.insert(&request, image(2048));

    assert!(cache.get(&request).is_none());
    assert_eq!(cache.stats().entry_count, 0);
}

#[test]
fn invalidate_entry() {
    let cache = create_cache(1024);
    let request = request("image");

    cache.insert(&request, image(128));

    assert!(cache.get(&request).is_some());

    cache.invalidate(&request);

    assert!(cache.get(&request).is_none());
}

#[test]
fn clear_cache() {
    let cache = create_cache(1024);

    cache.insert(&request("a"), image(128));
    cache.insert(&request("b"), image(128));

    cache.clear();

    assert!(cache.get(&request("a")).is_none());
    assert!(cache.get(&request("b")).is_none());
    assert_eq!(cache.stats().entry_count, 0);
}

#[test]
fn different_headers_have_different_cache_entries() {
    let cache = create_cache(1024);

    let first = request("image");

    let mut headers = HeaderMap::new();

    headers.insert(
        REFERER,
        HeaderValue::from_static("https://other.com/"),
    );

    let second = request("image")
        .with_headers(headers);

    cache.insert(&first, image(128));
    cache.insert(&second, image(256));

    assert_eq!(cache.get(&first).unwrap().size(), 128);
    assert_eq!(cache.get(&second).unwrap().size(), 256);
}

#[tokio::test]
async fn cached_loader_avoids_second_http_request() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![1, 2, 3], "image/png"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let transport = ImageLoader::new(
        LoaderConfig::default(),
    ).unwrap();

    let dedup = DeduplicatingLoader::new(transport);

    let loader = CachedImageLoader::new(
        dedup,
        create_cache(1024),
    );

    let request = ImageRequest::new(
        Url::parse(&server.uri()).unwrap(),
    );

    let first = loader.load(request.clone()).await.unwrap();
    let second = loader.load(request).await.unwrap();

    assert_eq!(first.bytes.as_ptr(), second.bytes.as_ptr());
    assert_eq!(loader.cache().stats().entry_count, 1);

    server.verify().await;
}

#[tokio::test]
async fn concurrent_cache_misses_are_deduplicated() {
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

    let transport = ImageLoader::new(
        LoaderConfig::default(),
    ).unwrap();

    let loader = CachedImageLoader::new(
        DeduplicatingLoader::new(transport),
        create_cache(1024),
    );

    let request = ImageRequest::new(
        Url::parse(&server.uri()).unwrap(),
    );

    let (a, b, c) = tokio::join!(
        loader.load(request.clone()),
        loader.load(request.clone()),
        loader.load(request),
    );

    assert!(a.is_ok());
    assert!(b.is_ok());
    assert!(c.is_ok());

    assert_eq!(loader.cache().stats().entry_count, 1);

    server.verify().await;
}

#[tokio::test]
async fn failed_requests_are_not_cached() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .expect(2)
        .mount(&server)
        .await;

    let transport = ImageLoader::new(
        LoaderConfig::default(),
    ).unwrap();

    let loader = CachedImageLoader::new(
        DeduplicatingLoader::new(transport),
        create_cache(1024),
    );

    let request = ImageRequest::new(
        Url::parse(&server.uri()).unwrap(),
    );

    assert!(loader.load(request.clone()).await.is_err());
    assert!(loader.load(request).await.is_err());

    assert_eq!(loader.cache().stats().entry_count, 0);

    server.verify().await;
}