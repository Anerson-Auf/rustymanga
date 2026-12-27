use super::*;
use domain::{Chapter, Translation};

#[test]
#[ignore = "live ReManga API and certificate chain"]
fn remanga_search_returns_shepherd_with_cover() {
    let dir = tempfile::tempdir().unwrap();
    let app = Mobile::new(dir.path().to_str().unwrap().into()).unwrap();
    let results = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.search(
            "remanga".into(),
            "Пастух".into(),
            None,
            CatalogFilters {
                sort: 0,
                hidden: vec![],
                choices: vec![],
            },
            1,
        ))
        .unwrap();
    assert!(results.titles.iter().any(|title| {
        title.slug == "shepherd-wizard"
            && title
                .cover
                .as_deref()
                .is_some_and(|url| url.starts_with("https://"))
    }));
}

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
                access: domain::Access::Closed {
                    paid: true,
                    opens_at: None,
                },
            },
            Translation {
                team: Some("Север".into()),
                external_id: "7".into(),
                access: domain::Access::Open,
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

#[test]
fn card_survives_pc_import_alias_read_and_restart() {
    use library_bridge::{Endpoint, Mode, Snapshot, receive};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().to_str().unwrap().to_string();
    let mut pc = title();
    pc.name = "Пастух-архимаг".into();
    pc.cover = Some("https://img.cdnlibs.org/cover.jpg".into());
    let mut alt = title();
    alt.site = "remanga".into();
    alt.name = "Пастух-волшебник".into();
    let mut lib = Library::default();
    let work = lib.work_mut(&pc.item());
    work.status = application::library::Status::Reading;
    work.aliases.push(alt.item().id.clone());
    work.last_read = 123;
    lib.record(Bookmark {
        id: alt.item().id,
        title: alt.name.clone(),
        cover: None,
        kind: None,
        number: "7".into(),
        volume: None,
        page: 5,
        preferred: None,
        favorite: true,
    });
    let remote = Snapshot::from_library(&lib);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let std::net::SocketAddr::V4(addr) = listener.local_addr().unwrap() else {
        unreachable!()
    };
    let endpoint = Endpoint::new(addr, Mode::Direct).unwrap();
    let code = endpoint.encode();
    let peer = std::thread::spawn(move || {
        for _ in 0..2 {
            let channel = endpoint.accept(listener.accept().unwrap().0).unwrap();
            receive(channel, remote.clone(), false, |_| Ok(())).unwrap();
        }
    });
    let app = Mobile::new(path.clone()).unwrap();
    assert!(app.synchronize(Some(code), false).unwrap().direct_ok);
    let imported = app.shelf().unwrap();
    assert_eq!(imported.history[0].title.name, pc.name);
    assert_eq!(imported.history[0].title.cover, pc.cover);
    assert_eq!(imported.history[0].title.referer, "https://mangalib.me/");
    assert_eq!(imported.history[0].page, 5);
    alt.cover = Some("https://api.remanga.org/cover.jpg".into());
    app.edit_work(
        alt.clone(),
        library::WorkEdit {
            status: "Читаю".into(),
            folders: vec![],
            watch: false,
            continuous: None,
        },
    )
    .unwrap();
    let volume = app.local_volume(
        alt.clone(),
        vec![library::LocalChapter {
            number: "8".into(),
            volume: None,
            site: pc.site.clone(),
            team: None,
        }],
    );
    app.progress(volume, 0, 0, 9, 0.2, false).unwrap();
    assert!(app.synchronize(None, false).unwrap().direct_ok);
    peer.join().unwrap();
    drop(app);
    let app = Mobile::new(path).unwrap();
    let shelf = app.shelf().unwrap();
    assert_eq!(shelf.works.len(), 1);
    assert_eq!(shelf.history.len(), 1);
    assert_eq!(shelf.works[0].title.name, alt.name);
    assert_eq!(shelf.history[0].title.cover, alt.cover);
    assert_eq!(shelf.history[0].title.referer, "https://remanga.org/");
    assert_eq!(shelf.history[0].page, 9);
    assert!(shelf.history[0].favorite);
    assert_eq!(shelf.works[0].aliases, ["mangalib:rust"]);
}
