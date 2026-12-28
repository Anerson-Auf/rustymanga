use super::*;
use application::library::Status;
use domain::{MangaId, SourceId};
use std::net::TcpListener;

fn book(read: u64, page: usize) -> Library {
    let mark = Bookmark {
        id: MangaId {
            source: SourceId::new("mangalib"),
            external_id: "1".into(),
        },
        title: "Test".into(),
        cover: None,
        number: "12".into(),
        volume: None,
        page,
        preferred: None,
        favorite: true,
        kind: None,
    };
    let mut lib = Library::default();
    lib.accounts.push(SourceId::new("private"));
    let w = lib.work_mut(&mark.item());
    w.last_read = read;
    w.offset = 0.4;
    w.status = Status::Reading;
    lib.record(mark);
    lib
}
#[test]
fn sync_keeps_furthest_chapter_separate_from_resume_and_local_filters() {
    use application::reader::{Book, Entry};
    let chapters = Book {
        chapters: (1..=20)
            .map(|i| Entry {
                number: i.to_string(),
                volume: None,
                editions: vec![],
            })
            .collect(),
        ..Default::default()
    };
    let mut pc = book(20, 7);
    let mut phone = book(10, 4);
    let item = pc.history[0].item();
    pc.work_mut(&item).exclude_splits = true;
    pc.track_page(&item, &chapters, 19, 0, 0.);
    let base = Snapshot::from_library(&phone);
    let mut result = base.clone();
    result.merge(&Snapshot::from_library(&pc), &base, true);
    result.apply(&mut phone);
    let w = phone.work(&item.id).unwrap();
    assert!(!w.exclude_splits);
    assert_eq!(w.read_through_index(&chapters), Some(19));
    phone.track_page(&item, &chapters, 6, 3, 0.);
    phone.history[0].number = "7".into();
    Snapshot::from_library(&phone).apply(&mut pc);
    assert_eq!(pc.history[0].number, "7");
    assert_eq!(
        pc.work(&item.id).unwrap().read_through_index(&chapters),
        Some(19)
    );
    assert!(pc.work(&item.id).unwrap().exclude_splits);
}

#[test]
fn sync_repairs_missing_artwork_without_renaming_a_local_title() {
    let mut pc = book(20, 7);
    let id = pc.history[0].id.clone();
    let mut item = pc.history[0].item();
    item.cover_url = Some("https://cdn.example/cover.png".into());
    pc.work_mut(&item).item.title = "Пастух-архимаг".into();
    let mut phone = book(10, 4);
    let local = "Пастух-волшебник";
    phone.work_mut(&phone.history[0].item()).item.title = local.into();
    let base = Snapshot::from_library(&phone);
    let mut result = base.clone();
    result.merge(&Snapshot::from_library(&pc), &base, true);
    result.apply(&mut phone);
    let work = phone.work(&id).unwrap();
    assert_eq!(work.item.title, local);
    assert_eq!(
        work.item.cover_url.as_deref(),
        Some("https://cdn.example/cover.png")
    );
    assert_eq!(phone.history[0].cover, work.item.cover_url);
    assert_eq!(phone.history[0].page, 7);
    assert_eq!(phone.history[0].title, local);
    assert!(!phone.reconcile());
}
#[test]
fn sync_keeps_totals_only_for_the_same_chapter_and_translation() {
    let mut pc = book(20, 7);
    let item = pc.history[0].item();
    pc.work_mut(&item).last_page_count = 62;
    let mut phone = book(30, 8);
    Snapshot::from_library(&phone).apply(&mut pc);
    assert_eq!(pc.work(&item.id).unwrap().last_page_count, 62);
    phone.history[0].number = "13".into();
    Snapshot::from_library(&phone).apply(&mut pc);
    assert_eq!(pc.work(&item.id).unwrap().last_page_count, 0);
    pc.work_mut(&item).last_page_count = 8;
    phone.history[0].preferred = Some(application::reader::Preference {
        source: item.id.source.clone(),
        branch: "alt".into(),
        team: None,
    });
    Snapshot::from_library(&phone).apply(&mut pc);
    assert_eq!(pc.work(&item.id).unwrap().last_page_count, 0);
}
#[test]
fn direct_sync_and_account_conflicts() {
    let pc = book(20, 7);
    let mobile = book(30, 8);
    let mut result = Snapshot::from_library(&pc);
    assert!(!serde_json::to_string(&result).unwrap().contains("private"));
    result.merge(
        &Snapshot::from_library(&mobile),
        &Snapshot::default(),
        false,
    );
    assert_eq!(result.0[0].mark.as_ref().unwrap().page, 8);
    let mut account = Snapshot::from_library(&book(21, 4));
    let before = Snapshot::from_library(&pc);
    account.merge(&result, &before, true);
    assert_eq!(account.0[0].mark.as_ref().unwrap().page, 4);
    let mut synced = book(1, 1);
    account.apply(&mut synced);
    assert_eq!(synced.accounts.len(), 1);
    let base = account.clone();
    account.merge(&result, &base, true);
    assert_eq!(account.0[0].mark.as_ref().unwrap().page, 8);
}
#[test]
fn folders_and_pin_removal_survive_roundtrip() {
    let mut lib = book(1, 1);
    lib.pins.push(lib.history[0].clone());
    let base = Snapshot::from_library(&lib);
    lib.pins.clear();
    lib.work_mut(&lib.history[0].item())
        .folders
        .push("Folder".into());
    let mut server = base.clone();
    server.merge(&Snapshot::from_library(&lib), &base, true);
    assert_eq!(server.0[0].work.folders, ["Folder"]);
    assert!(server.0[0].pins.is_empty());
}
#[test]
fn encrypted_frames_and_wrong_key() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = match listener.local_addr().unwrap() {
        std::net::SocketAddr::V4(v) => v,
        _ => unreachable!(),
    };
    let endpoint = Endpoint::new(addr, Mode::Direct).unwrap();
    let phone = Endpoint::parse(&endpoint.encode()).unwrap();
    let task = std::thread::spawn(move || {
        assert!(endpoint.accept(listener.accept().unwrap().0).is_err());
        let mut channel = endpoint.accept(listener.accept().unwrap().0).unwrap();
        let data = channel.receive().unwrap();
        assert_eq!(data, vec![42; 100000]);
        channel.send(b"done").unwrap();
    });
    assert!(
        Endpoint::new(addr, Mode::Direct)
            .unwrap()
            .connect()
            .is_err()
    );
    let mut channel = phone.connect().unwrap();
    channel.send(&vec![42; 100000]).unwrap();
    assert_eq!(channel.receive().unwrap(), b"done");
    task.join().unwrap();
}
#[test]
fn local_account_persists_and_rejects_foreign_address() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::new("192.168.1.100:4000".parse().unwrap(), Mode::Account).unwrap();
    assert!(Endpoint::parse(&endpoint.encode().replace("192.168.1.100", "8.8.8.8")).is_err());
    let link = Link::save(dir.path(), endpoint).unwrap();
    link.acknowledge(&Snapshot::from_library(&book(1, 4)))
        .unwrap();
    Link::remove(dir.path(), Mode::Account).unwrap();
    assert!(link.acknowledge(&Snapshot::default()).is_err());
}

#[test]
fn separated_editions_survive_stale_peers_and_account_round_trips() {
    let mut device = book(20, 7);
    let primary = device.history[0].item();
    let mut other = primary.clone();
    other.id.source = SourceId::new("remanga");
    device.attach(&primary, &other.id).unwrap();
    let previous = Snapshot::from_library(&device);
    device.detach(&other, &primary.id);
    let separated = Snapshot::from_library(&device);

    for (mut local, incoming, is_account) in [
        (previous.clone(), &separated, true),
        (separated.clone(), &previous, false),
    ] {
        local.merge(incoming, &previous, is_account);
        let wire = Snapshot::decode(&serde_json::to_vec(&local).unwrap()).unwrap();
        for mut restored in [Library::default(), device.clone(), book(20, 7)] {
            wire.apply(&mut restored);
            assert!(restored.separated(&primary.id, &other.id));
            assert_eq!(restored.collection.works.len(), 2);
            assert_eq!(restored.find(&primary.id).unwrap().page, 7);
            assert!(restored.find(&other.id).is_none());
        }
        let mut linked = device.clone();
        linked.attach(&primary, &other.id).unwrap();
        let mut server = wire.clone();
        server.merge(&Snapshot::from_library(&linked), &wire, true);
        let mut copy = device.clone();
        server.apply(&mut copy);
        assert_eq!(copy.collection.works.len(), 1);
        assert!(copy.work(&primary.id).unwrap().matches(&other.id));
        assert_eq!(copy.find(&other.id).unwrap().page, 7);
    }
}

#[test]
fn direct_and_account_exchange_keep_server_progress_on_conflict() {
    fn roundtrip(mode: Mode, state: Snapshot, client: &Snapshot, base: &Snapshot) -> Snapshot {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let std::net::SocketAddr::V4(addr) = listener.local_addr().unwrap() else {
            unreachable!()
        };
        let endpoint = Endpoint::new(addr, mode).unwrap();
        let peer = Endpoint::parse(&endpoint.encode()).unwrap();
        let job = std::thread::spawn(move || {
            let channel = endpoint.accept(listener.accept().unwrap().0).unwrap();
            receive(channel, state, mode == Mode::Account, |_| Ok(())).unwrap()
        });
        let result = exchange(&peer, client, base).unwrap();
        assert_eq!(
            serde_json::to_vec(&result).unwrap(),
            serde_json::to_vec(&job.join().unwrap()).unwrap()
        );
        result
    }
    let old = Snapshot::from_library(&book(10, 1));
    let local = Snapshot::from_library(&book(30, 8));
    let mut pc = book(40, 9);
    let mut tab = pc.history[0].item();
    pc.work_mut(&tab).set_wait(7);
    tab.id.external_id = "tab-only".into();
    let via_wifi = roundtrip(
        Mode::Direct,
        Snapshot::from_desktop(&pc, vec![tab.clone()]),
        &local,
        &old,
    );
    assert_eq!(via_wifi.0[0].mark.as_ref().unwrap().page, 9);
    let mut phone = Library::default();
    via_wifi.apply(&mut phone);
    assert_eq!(phone.collection.desktop_tabs[0].id, tab.id);
    assert_eq!(phone.collection.works[0].wait_for, 7);
    assert!(phone.work(&tab.id).is_none());
    let via_server = roundtrip(
        Mode::Account,
        Snapshot::from_library(&book(20, 3)),
        &via_wifi,
        &old,
    );
    let mut client = book(30, 8);
    via_server.apply(&mut client);
    assert_eq!(client.history[0].page, 3);
    assert_eq!(client.collection.desktop_tabs[0].id, tab.id);
    assert_eq!(client.collection.works[0].wait_for, 7);
    assert!(client.work(&tab.id).is_none());
    assert_eq!(client.accounts.len(), 1);
}

#[test]
fn personal_rating_sync_is_independent_of_progress_and_remembers_removal() {
    let mut pc = book(20, 7);
    let mut phone = book(10, 4);
    let item = pc.history[0].item();
    let old = Snapshot::from_library(&phone);
    phone
        .work_mut(&item)
        .rate(Some(9), &["Action".into()], &["Magic".into()]);
    let mut result = Snapshot::from_library(&pc);
    result.merge(&Snapshot::from_library(&phone), &old, true);
    result.apply(&mut pc);
    assert_eq!(pc.interests().tags[0].name, "Magic");
    assert_eq!(pc.history[0].page, 7);
    old.apply(&mut pc);
    assert_eq!(pc.work(&item.id).unwrap().score(), Some(9));
    pc.work_mut(&item).rate(None, &[], &[]);
    let mut merged = Snapshot::from_library(&phone);
    merged.merge(&Snapshot::from_library(&pc), &result, false);
    merged.apply(&mut phone);
    result.apply(&mut phone);
    assert!(phone.work(&item.id).unwrap().has_rating_record());
    assert_eq!(phone.interests().rated, 0);
}

#[test]
fn desktop_tabs_do_not_create_reading_history_or_echo_from_phone() {
    let item = book(1, 1).history[0].item();
    let desktop = Snapshot::from_desktop(&Library::default(), vec![item.clone()]);
    let mut server = Snapshot::default();
    server.merge(&desktop, &Snapshot::default(), true);
    let mut phone = Library::default();
    let wire = Snapshot::decode(&serde_json::to_vec(&server).unwrap()).unwrap();
    wire.apply(&mut phone);
    assert_eq!(phone.collection.desktop_tabs[0].id, item.id);
    assert!(phone.collection.works.is_empty() && phone.history.is_empty());
    assert!(Snapshot::from_library(&phone).0.is_empty());
    let closed = Snapshot::from_desktop(&phone, vec![]);
    server.merge(&closed, &desktop, true);
    server.apply(&mut phone);
    assert!(phone.collection.desktop_tabs.is_empty());
    assert!(phone.collection.works.is_empty());
    server.merge(&Snapshot::from_desktop(&book(1, 1), vec![]), &desktop, true);
    server.apply(&mut phone);
    assert!(phone.collection.desktop_tabs.is_empty());
    assert_eq!(phone.history.len(), 1);
}
