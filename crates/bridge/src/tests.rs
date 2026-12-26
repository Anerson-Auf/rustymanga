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
