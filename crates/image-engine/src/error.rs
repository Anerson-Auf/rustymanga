use thiserror::Error;

#[derive(Debug, Error)]
pub enum ImageError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Image exceeds maximum allowed size of {limit} bytes")]
    SizeLimitExceeded { limit: usize },

    #[error("Unexpected content type: {0}")]
    InvalidContentType(String),

    #[error("Image response has an empty body")]
    EmptyBody,

    #[error("Image loader semaphore is closed")]
    LoaderClosed,

    #[error("Invalid loader configuration: {0}")]
    InvalidConfig(&'static str),

    #[error("Unsupported URL scheme: {0}")]
    UnsupportedScheme(String),
}

pub type ImageResult<T> = Result<T, ImageError>;
