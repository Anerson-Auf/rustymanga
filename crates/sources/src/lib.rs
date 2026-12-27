mod account;
mod dates;
pub mod mangalib;
pub mod network;
pub mod remanga;
mod web;
pub use account::AccountChapter;
pub use web::{Site, WebSource};

use application::{SourceRegistry, ports::SourceResult};

pub fn registry() -> SourceResult<SourceRegistry> {
    registry_with(&Default::default())
}
pub fn registry_with(
    routes: &std::collections::BTreeMap<String, String>,
) -> SourceResult<SourceRegistry> {
    let route = |name: &str| routes.get(name).map(String::as_str);
    let mut registry = SourceRegistry::new();
    registry.register(mangalib::MangaLibSource::routed(false, route("mangalib"))?);
    registry.register(mangalib::MangaLibSource::routed(true, route("slashlib"))?);
    registry.register(remanga::ReMangaSource::routed(route("remanga"))?);
    for site in [Site::Buff, Site::Read, Site::Com] {
        registry.register(WebSource::routed(
            site,
            route(match site {
                Site::Buff => "mangabuff",
                Site::Read => "readmanga",
                Site::Com => "com-x.life",
            }),
        )?);
    }
    Ok(registry)
}
