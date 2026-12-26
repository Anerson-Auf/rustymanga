mod api;
mod throttle;
pub use throttle::RateLimited;
pub(crate) mod dto;
mod mapping;

pub use api::MangaLibSource;

#[cfg(test)]
mod tests;
