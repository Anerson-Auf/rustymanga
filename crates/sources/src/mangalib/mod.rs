mod api;
mod throttle;
pub use throttle::RateLimited;
pub(crate) mod dto;
mod mapping;

pub use api::MangaLibSource;

// Use the final site directly. The old SlashLib host may fail before its redirect.
pub const SLASHLIB_ORIGIN: &str = "https://v2.shlib.life/";
pub const SLASHLIB_HOSTS: &[&str] = &["v2.shlib.life", "v2.slashlib.me", "slashlib.me"];

#[cfg(test)]
mod tests;
