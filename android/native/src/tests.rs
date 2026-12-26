use super::*;
use domain::{Chapter, Translation};

fn title() -> Title {
    Title {
        site: "mangalib".into(),
        slug: "rust".into(),
        name: "Лисья тропа".into(),
        english: None,
        cover: None,
        referer: String::new(),
        kind: Some("Манга".into()),
        year: Some(2024),
        original: None,
    }
}

#[test]
fn shelf_survives_restart_and_pins_keep_their_edition() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap().to_string();
    let title = title();
    let chapter = Chapter {
        manga_id: title.item().id,
        external_id: "42".into(),
        number: "42".into(),
        volume: Some("2".into()),
        title: None,
        translations: vec![
            Translation {
                team: None,
                external_id: "1".into(),
                locked: true,
            },
            Translation {
                team: Some("Север".into()),
                external_id: "7".into(),
                locked: false,
            },
        ],
    };
    let volume = Arc::new(Volume {
        title: title.clone(),
        book: Book {
            chapters: reader::merge(vec![chapter]),
            ..Default::default()
        },
    });
    let row = volume.rows().pop().unwrap();
    assert_eq!(row.choices.len(), 1);
    assert_eq!(row.choices[0].index, 1);
    let link = row.choices[0].link.clone().unwrap();
    let page = "https://img.cdnlibs.org/chapters/42/one.jpg".to_string();
    assert!(
        volume
            .import_pages(0, 1, link.clone(), vec![page.clone()])
            .is_ok()
    );
    assert!(
        volume
            .import_pages(0, 1, link.replace("bid=7", "bid=8"), vec![page])
            .is_err()
    );
    assert!(
        volume
            .import_pages(
                0,
                1,
                link,
                vec!["https://example.com/chapters/42/test.jpg".into()]
            )
            .is_err()
    );
    {
        let app = Mobile::new(path.clone()).unwrap();
        app.mode(true).unwrap();
        app.favorite(title).unwrap();
        app.progress(volume.clone(), 0, 1, 7, 0., true).unwrap();
        app.progress(volume.clone(), 0, 1, 8, 0.375, false).unwrap();
        assert!(app.progress(volume.clone(), 2, 1, 0, 0., false).is_err());
    }
    let app = Mobile::new(path).unwrap();
    let saved = app.shelf().unwrap();
    assert!(saved.continuous && saved.history[0].favorite);
    assert_eq!(saved.history[0].page, 8);
    assert_eq!(saved.works[0].offset, 0.375);
    assert_eq!(saved.pins[0].page, 7);
    assert_eq!(
        app.library.lock().unwrap().1.pins[0]
            .preferred
            .as_ref()
            .unwrap()
            .branch,
        "7"
    );
    assert!(
        app.progress(volume, 0, 1, 7, 0., true)
            .unwrap()
            .pins
            .is_empty()
    );
}

#[test]
fn credit_keeps_site_role_and_id() {
    for role in [
        Role::Author,
        Role::Artist,
        Role::AuthorArtist,
        Role::Publisher,
        Role::Team,
    ] {
        let by = Byline {
            site: "slashlib".into(),
            role: role.label().into(),
            id: 55,
            name: "Север".into(),
        };
        let (site, credit) = by.credit().unwrap();
        assert_eq!(site.as_str(), "slashlib");
        assert_eq!(credit.role, role);
        assert_eq!(credit.id, 55);
    }
}
