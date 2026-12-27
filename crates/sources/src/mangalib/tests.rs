use crate::mangalib::MangaLibSource;
use application::ports::{MangaSource, SourceResult};
const TEST_MANGA: &str = "5757--yeonae-hyeokmyeong";

#[tokio::test]
async fn get_chapters() -> SourceResult<()> {
    let source = MangaLibSource::new()?;
    let chapters = source.get_chapters(TEST_MANGA).await?;

    assert!(!chapters.is_empty());

    dbg!(chapters.len());
    dbg!(chapters.get(5));

    Ok(())
}

#[tokio::test]
async fn get_info() -> SourceResult<()> {
    let source = MangaLibSource::new()?;
    let info = source.get_info(TEST_MANGA).await?;

    assert!(!info.title.is_empty());
    assert_eq!(info.id.external_id, TEST_MANGA);

    dbg!(&info);

    Ok(())
}
#[tokio::test]
async fn get_chapter_pages_success() {
    use application::ports::MangaSource;
    use domain::{Chapter, MangaId, Translation};

    let source = MangaLibSource::new().unwrap();

    let translation = Translation {
        team: None,
        access: domain::Access::Open,
        external_id: "4667".into(),
    };

    let chapter = Chapter {
        manga_id: MangaId {
            source: source.id(),
            external_id: "7965--chainsaw-man".into(),
        },
        external_id: "223269".into(),
        number: "1".into(),
        volume: Some("1".into()),
        title: None,
        translations: vec![Translation {
            team: None,
            access: domain::Access::Open,
            external_id: "4667".into(),
        }],
    };

    let pages = source.get_pages(&chapter, &translation).await.unwrap();

    assert!(!pages.is_empty());

    for (index, page) in pages.iter().enumerate() {
        assert_eq!(page.index, index as u32);
        assert!(page.image_url.starts_with("https://"));
        assert!(page.width.unwrap_or_default() > 0);
        assert!(page.height.unwrap_or_default() > 0);
    }

    println!("Total pages: {}", pages.len());
    println!("First page: {:#?}", pages.first());
    let response = reqwest::Client::new()
        .get(&pages[0].image_url)
        .header("Referer", "https://mangalib.me/")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap();

    assert!(content_type.starts_with("image/"));

    let bytes = response.bytes().await.unwrap();

    assert!(!bytes.is_empty());

    println!("Downloaded image: {} bytes", bytes.len());
}
#[tokio::test]
async fn search_success() {
    use application::ports::MangaSource;

    let source = MangaLibSource::new().unwrap();

    let page = source.search("chainsaw", 1).await.unwrap();

    assert!(!page.results.is_empty());
    assert_eq!(page.page, 1);

    assert!(
        page.results
            .iter()
            .any(|item| { item.id.external_id == "7965--chainsaw-man" })
    );

    println!("Results: {}", page.results.len());
    println!("Has next: {}", page.has_next);
    println!("First result: {:#?}", page.results.first());
}

#[tokio::test]
async fn search_invalid_page() {
    use application::ports::MangaSource;

    let source = MangaLibSource::new().unwrap();

    assert!(source.search("chainsaw", 0).await.is_err());
}
#[tokio::test]
#[ignore = "uses live MangaLib API"]
async fn unbranched_and_tag_catalog() -> SourceResult<()> {
    let src = MangaLibSource::new()?;
    let list = src.get_chapters("34466--jeonjijeog-dogja-sijeom_").await?;
    let first = list.iter().find(|c| c.number == "1").unwrap();
    let pages = src.get_pages(first, &first.translations[0]).await?;
    assert!(!pages.is_empty());
    let results = src.catalog(&["Демоны".into()], 1).await?;
    assert!(!results.results.is_empty());
    Ok(())
}

#[tokio::test]
#[ignore = "live MangaLib API"]
async fn contributor_catalog() -> SourceResult<()> {
    use domain::manga::Role;
    let site = MangaLibSource::new()?;
    let info = site.get_info("195--naruto").await?;
    for (role, id) in [
        (Role::AuthorArtist, 74904),
        (Role::Publisher, 165),
        (Role::Team, 9),
    ] {
        let link = info
            .credits
            .iter()
            .find(|c| c.role == role && c.id == id)
            .unwrap();
        let q = application::catalog::Query {
            credit: Some((site.id(), link.clone())),
            ..Default::default()
        };
        let page = q.fetch(&site, &Default::default(), 1).await?;
        assert!(page.results.iter().any(|item| item.id == info.id));
        assert!(
            !page
                .results
                .iter()
                .any(|item| item.id.external_id.starts_with("29916--"))
        );
        assert!(!q.supported(&MangaLibSource::slashlib()?, &Default::default()));
    }
    Ok(())
}

#[test]
fn typed_filters_use_distinct_ids_and_exclusions() {
    use application::catalog::{Facet, FacetKind::*};
    let genre = Facet {
        kind: Genre,
        name: "Магия".into(),
    };
    let tag = Facet {
        kind: Tag,
        name: "Магия".into(),
    };
    let terms = [(genre.clone(), 85), (tag.clone(), 170)];
    for (f, excluded, expected) in [
        (&genre, false, ("genres[]", 85)),
        (&tag, false, ("tags[]", 170)),
        (&genre, true, ("genres_exclude[]", 85)),
        (&tag, true, ("tags_exclude[]", 170)),
    ] {
        assert_eq!(
            super::api::facet_param(&terms, f, excluded).unwrap(),
            expected
        );
    }
    assert!(super::api::facet_param(&terms[..1], &tag, false).is_err());
}

#[tokio::test]
#[ignore = "public MangaLib API"]
async fn typed_filters_match_title_metadata() -> SourceResult<()> {
    use application::catalog::{Facet, FacetKind::*, Query};
    let site = MangaLibSource::new()?;
    let mut q = Query::default();
    for (kind, name) in [(Tag, "ГГ имба"), (Genre, "Боевик")] {
        Facet {
            kind,
            name: name.into(),
        }
        .cycle(&mut q.facets);
    }
    let page = q.fetch(&site, &Default::default(), 1).await?;
    let first = page.results.first().ok_or("Пустая выдача")?;
    let info = site.get_info(&first.id.external_id).await?;
    assert!(info.genres.iter().any(|g| g.name == "Боевик"));
    assert!(info.tags.iter().any(|t| t.name == "ГГ имба"));
    for kind in [Genre, Tag] {
        Facet {
            kind,
            name: "Магия".into(),
        }
        .cycle(&mut q.facets);
    }
    let page = q.fetch(&site, &Default::default(), 1).await?;
    let info = site
        .get_info(&page.results.first().ok_or("Пустая выдача")?.id.external_id)
        .await?;
    for name in ["Боевик", "Магия"] {
        assert!(info.genres.iter().any(|g| g.name == name));
    }
    for name in ["ГГ имба", "Магия"] {
        assert!(info.tags.iter().any(|t| t.name == name));
    }
    Ok(())
}

#[test]
fn restrictions_are_per_branch_and_open_access_wins() {
    use domain::{Access, Translation};
    fn access(json: &str) -> Access {
        let branch: super::dto::MangaLibBranch = serde_json::from_str(json).unwrap();
        Translation::from(branch).access
    }
    assert_eq!(access(r#"{"expired_type":0}"#), Access::Open);
    assert_eq!(
        access(r#"{"expired_type":1,"restricted_view":{"is_open":true,"price":15}}"#),
        Access::Open
    );
    let access15 = access(
        r#"{"expired_type":1,"restricted_view":{"is_open":false,"expired_at":"2026-12-31T21:00:00Z","price":null}}"#,
    );
    assert!(access15.locked() && access15.paid());
    assert_eq!(access15.opens_at(), Some(1798750800));
    assert_eq!(
        access(r#"{"restricted_view":{"is_open":false,"expired_at":"bad date"}}"#),
        Access::Closed {
            paid: false,
            opens_at: None
        }
    );
    assert!(access(r#"{"restricted_view":{"is_open":false,"price":20}}"#).paid());
}
