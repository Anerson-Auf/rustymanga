use super::{ReMangaSource, dto::ReMangaCover};

const SLUG: &str = "rmsurviving-with-soup-rice-on-the-northern-front";

#[tokio::test]
async fn get_title_success() {
    let source = ReMangaSource::new().unwrap();
    let title = source.get_title(SLUG).await.unwrap();

    println!("{title:#?}");

    assert!(title.id > 0);
    assert!(!title.main_name.is_empty());
    assert_eq!(title.dir, SLUG);
}

#[tokio::test]
async fn get_branches_success() {
    let source = ReMangaSource::new().unwrap();
    let title = source.get_title(SLUG).await.unwrap();

    assert!(!title.branches.is_empty());

    for branch in &title.branches {
        println!("{branch:#?}");
        assert!(branch.id > 0);
    }
}

#[tokio::test]
async fn get_chapters_success() {
    let source = ReMangaSource::new().unwrap();
    let title = source.get_title(SLUG).await.unwrap();

    let branch_id = title.primary_branch_id().unwrap();

    let chapters = source.get_chapters(branch_id).await.unwrap();

    println!("Total chapters: {}", chapters.len());

    for chapter in &chapters {
        println!("{chapter:#?}");
    }

    assert!(!chapters.is_empty());
    assert!(chapters.iter().all(|chapter| chapter.id > 0));
}

#[tokio::test]
async fn get_nonexistent_title() {
    let source = ReMangaSource::new().unwrap();

    let result = source.get_title("nonexistent-manga-test-93847123").await;

    assert!(result.is_err());
}

#[test]
fn cover_prefers_high_quality() {
    let cover = ReMangaCover {
        low: Some("low.jpg".into()),
        mid: Some("mid.jpg".into()),
        high: Some("high.jpg".into()),
    };

    assert_eq!(cover.best_quality(), Some("high.jpg"));
}

#[test]
fn cover_falls_back_to_low_quality() {
    let cover = ReMangaCover {
        low: Some("low.jpg".into()),
        mid: None,
        high: None,
    };

    assert_eq!(cover.best_quality(), Some("low.jpg"));
}
#[tokio::test]
async fn domain_get_info_success() {
    use application::ports::MangaSource;

    let source = ReMangaSource::new().unwrap();

    let info = MangaSource::get_info(&source, SLUG).await.unwrap();

    assert_eq!(info.id.external_id, SLUG);
    assert!(!info.title.is_empty());
    assert!(!info.original_title.is_empty());
    assert!(!info.genres.is_empty());

    println!("{info:#?}");
}

#[tokio::test]
async fn domain_get_chapters_success() {
    use application::ports::MangaSource;

    let source = ReMangaSource::new().unwrap();

    let chapters = MangaSource::get_chapters(&source, SLUG).await.unwrap();

    assert!(!chapters.is_empty());

    for chapter in &chapters {
        assert_eq!(chapter.manga_id.external_id, SLUG);
        assert!(!chapter.external_id.is_empty());
        assert!(!chapter.number.is_empty());
        assert!(!chapter.translations.is_empty());
    }

    println!("{chapters:#?}");
}

#[tokio::test]
async fn source_is_object_safe() {
    use application::ports::MangaSource;

    let source: Box<dyn MangaSource> = Box::new(ReMangaSource::new().unwrap());

    let info = source.get_info(SLUG).await.unwrap();
    let chapters = source.get_chapters(SLUG).await.unwrap();

    assert!(!info.title.is_empty());
    assert!(!chapters.is_empty());
}
#[tokio::test]
async fn get_chapter_content_success() {
    let source = ReMangaSource::new().unwrap();

    let content = source.fetch_chapter_content(2831884).await.unwrap();

    assert_eq!(content.id, 2831884);
    assert_eq!(content.branch_id, 257784);
    assert!(!content.pages.is_empty());
}

#[tokio::test]
async fn get_chapter_pages_success() {
    use application::ports::MangaSource;

    let source = ReMangaSource::new().unwrap();

    let chapters = MangaSource::get_chapters(&source, SLUG).await.unwrap();

    let chapter = chapters
        .iter()
        .find(|chapter| chapter.external_id == "2831884")
        .expect("First chapter not found");

    let translation = chapter.translations.first().expect("Translation not found");

    let pages = source.get_pages(chapter, translation).await.unwrap();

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
        .header("Referer", "https://remanga.org/")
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

    let source = ReMangaSource::new().unwrap();

    let page = source.search("chainsaw", 1).await.unwrap();

    assert!(!page.results.is_empty());
    assert_eq!(page.page, 1);

    assert!(
        page.results
            .iter()
            .any(|item| { item.id.external_id == "chainsaw-bomb" })
    );

    println!("Results: {}", page.results.len());
    println!("Has next: {}", page.has_next);
    println!("First result: {:#?}", page.results.first());
}

#[tokio::test]
async fn search_invalid_page() {
    use application::ports::MangaSource;

    let source = ReMangaSource::new().unwrap();

    assert!(source.search("chainsaw", 0).await.is_err());
}

#[test]
fn remanga_pagination_formats() {
    use super::dto::{PageLink, ReMangaPage};
    let read = |s| serde_json::from_str::<ReMangaPage<u32>>(s).unwrap();
    let first = read(r#"{"next":2,"previous":null,"results":[56]}"#);
    assert!(matches!(first.next, Some(PageLink::Number(2))));
    let last = read(r#"{"next":null,"previous":1,"results":[1]}"#);
    assert!(last.next.is_none());
    assert!(matches!(last.previous, Some(PageLink::Number(1))));
    let linked = read(r#"{"next":"/api/v2/titles/chapters/?page=2","results":[]}"#);
    assert!(matches!(linked.next, Some(PageLink::Url(_))));
}

#[tokio::test]
#[ignore = "live ReManga"]
async fn remanga_pagination_live() {
    let source = ReMangaSource::new().unwrap();
    let rows = application::ports::MangaSource::get_chapters(&source, "the-cost-of-violence")
        .await
        .unwrap();
    assert!(rows.len() >= 56);
    assert!(rows.iter().any(|c| c.number == "1"));
    assert!(rows.iter().any(|c| c.number == "56"));
}
