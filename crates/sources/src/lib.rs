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
#[cfg(test)]
#[tokio::test]
#[ignore = "uses public source catalogues"]
async fn timeline_live() {
    use application::{catalog::*, timeline::*};
    let registry = registry().unwrap();
    let filters = Filters {
        sort: Sort::Updated,
        hidden: vec![],
    };
    let all = terms(&registry).await;
    for (facet, sites) in all.iter().filter(|(t, _)| {
        matches!(
            t.name.to_lowercase().as_str(),
            "гг имба" | "боевик" | "экшен"
        )
    }) {
        println!("{facet:?} {sites:?}");
    }
    let checks = registry
        .iter()
        .filter(|s| s.supports_updates())
        .map(|s| async {
            let q = Query::default();
            let data = s.candidates(&q, &filters, 1).await;
            let name = s.id();
            match data {
                Ok(rows) => {
                    if let Some((r, t)) = rows.rows.first() {
                        let time = if let Some(t) = t {
                            Ok(Some(*t))
                        } else {
                            s.resolve(&r.id.external_id, &q, true).await
                        };
                        println!(
                            "{name:?} {} {:?} {time:?} more={}",
                            rows.rows.len(),
                            r.id.external_id,
                            rows.more
                        );
                    } else {
                        println!("empty {name:?}")
                    }
                }
                Err(err) => println!("{name:?} {err:?}"),
            }
        });
    futures::future::join_all(checks).await;
    for flexible in [false, true] {
        let mut query = Query::default();
        for (kind, name) in [
            (FacetKind::Genre, "Боевик"),
            (FacetKind::Tag, "ГГ имба"),
            (FacetKind::Genre, "Экшен"),
        ] {
            if flexible || name != "Экшен" {
                Facet {
                    kind,
                    name: name.into(),
                }
                .cycle(&mut query.facets)
            }
        }
        let mut feed = Feed::new(&registry, query, filters.clone(), flexible);
        let batch = feed.next(5).await;
        println!(
            "{flexible} {:?} failed {:?} skipped {:?} more={}",
            batch
                .results
                .iter()
                .map(|r| r.id.source.as_str())
                .collect::<Vec<_>>(),
            batch.failed,
            batch.skipped,
            batch.more
        );
        assert!(
            !batch
                .failed
                .iter()
                .any(|id| id == "remanga" || id == "mangalib")
        );
        assert!(!batch.results.is_empty());
    }
}

#[cfg(test)]
#[tokio::test]
#[ignore = "uses public MangaLib and ReManga catalogues"]
async fn catalog_verified_editions_live() {
    use application::{catalog::EditionIndex, reader::Library};
    let registry = registry().unwrap();
    let mut rows = vec![];
    for (site, query, slug) in [
        (
            "mangalib",
            "Разнорабочий Ким",
            "272739--nogada-gimssi-jadongsanyang-eulo-kkul-ppabnida",
        ),
        (
            "remanga",
            "Ким-строитель",
            "rmnogada-kim-honey-by-automatic-hunting",
        ),
    ] {
        let source = registry.get(&domain::SourceId::new(site)).unwrap();
        let page = source.search(query, 1).await.unwrap();
        rows.push(
            page.results
                .into_iter()
                .find(|r| r.id.external_id == slug)
                .unwrap(),
        );
    }
    let mut index = EditionIndex::default();
    index.verify(&registry, &rows).await;
    let library = Library::default();
    let groups = library.group_catalog(&rows, &index);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].len(), 2);
    assert!(index.candidates(&rows).is_empty());
}
