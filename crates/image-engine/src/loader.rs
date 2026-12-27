use std::{sync::Arc, time::Duration};

use bytes::{Bytes, BytesMut};
use reqwest::{Client, header::CONTENT_TYPE};
use tokio::sync::Semaphore;

use crate::{
    error::{ImageError, ImageResult},
    request::ImageRequest,
};

#[derive(Debug, Clone)]
pub struct LoaderConfig {
    pub max_concurrent_downloads: usize,
    pub max_image_size: usize,
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
}

impl Default for LoaderConfig {
    fn default() -> Self {
        Self {
            max_concurrent_downloads: 6,
            max_image_size: 20 * 1024 * 1024,
            connect_timeout: Duration::from_secs(5),
            request_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImageData {
    pub bytes: Bytes,
    pub content_type: String,
}

impl ImageData {
    pub fn size(&self) -> usize {
        self.bytes.len()
    }
}

#[derive(Clone)]
pub struct ImageLoader {
    client: Client,
    routes: std::collections::HashMap<String, Client>,
    semaphore: Arc<Semaphore>,
    max_image_size: usize,
}

impl ImageLoader {
    pub fn new(config: LoaderConfig) -> ImageResult<Self> {
        if config.max_concurrent_downloads == 0
            || config.max_concurrent_downloads > Semaphore::MAX_PERMITS
        {
            return Err(ImageError::InvalidConfig(
                "Invalid concurrent downloads limit",
            ));
        }

        if config.max_image_size == 0 {
            return Err(ImageError::InvalidConfig(
                "Maximum image size must be greater than zero",
            ));
        }

        let client = Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .build()?;

        Ok(Self {
            client,
            routes: Default::default(),
            semaphore: Arc::new(Semaphore::new(config.max_concurrent_downloads)),
            max_image_size: config.max_image_size,
        })
    }

    pub fn with_routes(mut self, routes: Vec<(String, String)>) -> ImageResult<Self> {
        for (site, url) in routes {
            let cfg = LoaderConfig::default();
            let client = Client::builder()
                .timeout(cfg.request_timeout)
                .connect_timeout(cfg.connect_timeout)
                .proxy(reqwest::Proxy::all(url)?)
                .build()?;
            self.routes.insert(site, client);
        }
        Ok(self)
    }
    pub async fn load(&self, request: ImageRequest) -> ImageResult<ImageData> {
        if !matches!(request.url.scheme(), "http" | "https") {
            return Err(ImageError::UnsupportedScheme(
                request.url.scheme().to_owned(),
            ));
        }

        let _permit = self
            .semaphore
            .acquire()
            .await
            .map_err(|_| ImageError::LoaderClosed)?;

        let client = request
            .headers
            .get(reqwest::header::REFERER)
            .and_then(|h| h.to_str().ok())
            .and_then(|site| self.routes.get(site))
            .unwrap_or(&self.client);
        let mut response = client
            .get(request.url)
            .headers(request.headers)
            .send()
            .await?
            .error_for_status()?;

        let mut content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();

        let binary = content_type
            .split(';')
            .next()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/octet-stream"));
        if !binary && !content_type.to_ascii_lowercase().starts_with("image/") {
            return Err(ImageError::InvalidContentType(content_type));
        }

        if response
            .content_length()
            .is_some_and(|length| length > self.max_image_size as u64)
        {
            return Err(ImageError::SizeLimitExceeded {
                limit: self.max_image_size,
            });
        }

        let mut buffer = BytesMut::new();

        while let Some(chunk) = response.chunk().await? {
            if chunk.len() > self.max_image_size - buffer.len() {
                return Err(ImageError::SizeLimitExceeded {
                    limit: self.max_image_size,
                });
            }

            buffer.extend_from_slice(&chunk);
        }

        if buffer.is_empty() {
            return Err(ImageError::EmptyBody);
        }

        if binary {
            // Some CDNs serve WebP as generic binary data. Only cache supported images.
            let Ok(
                format @ (image::ImageFormat::WebP
                | image::ImageFormat::Png
                | image::ImageFormat::Jpeg
                | image::ImageFormat::Gif),
            ) = image::guess_format(&buffer)
            else {
                return Err(ImageError::InvalidContentType(content_type));
            };
            content_type = format.to_mime_type().to_owned();
        }

        Ok(ImageData {
            bytes: buffer.freeze(),
            content_type,
        })
    }

    pub fn available_permits(&self) -> usize {
        self.semaphore.available_permits()
    }
}
