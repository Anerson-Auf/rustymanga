use crate::{
    library::{Status, Work},
    reader::Library,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub struct Store {
    db: Connection,
    base: PathBuf,
    previous: HashMap<String, Arc<Work>>,
    backup_day: u64,
}

impl Store {
    pub fn open(base: &Path) -> Result<(Self, Library)> {
        std::fs::create_dir_all(base)?;
        let mut db = Connection::open(base.join("library.sqlite3"))?;
        db.busy_timeout(std::time::Duration::from_secs(3))?;
        let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > 1 {
            return Err("Эта библиотека создана более новой версией".into());
        }
        if version == 0 {
            let tx = db.transaction()?;
            tx.execute_batch(
                "CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL);
            CREATE TABLE works (uid TEXT PRIMARY KEY, data TEXT NOT NULL);
            PRAGMA user_version=1;",
            )?;
            tx.commit()?;
        }
        let data: Option<String> = db
            .query_row("SELECT data FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()?;
        let mut store = Self {
            db,
            base: base.into(),
            previous: Default::default(),
            backup_day: 0,
        };
        let mut state;
        let migrate = data.is_none();
        if let Some(json) = data {
            state = serde_json::from_str::<Library>(&json)?;
            let mut q = store
                .db
                .prepare("SELECT uid,data FROM works ORDER BY rowid")?;
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (uid, raw) = row?;
                let w = Arc::new(serde_json::from_str::<Work>(&raw)?);
                if w.uid != uid {
                    return Err("Неверный идентификатор произведения".into());
                }
                store.previous.insert(uid, w.clone());
                state.collection.works.push(w);
            }
        } else {
            state = Library::read(&base.join("library.json"))?;
            for mark in state.history.clone() {
                if state.work(&mark.id).is_none() {
                    state.work_mut(&mark.item()).status = Status::Reading;
                }
            }
        }
        let before = state.portable();
        if state.reconcile() {
            let backup = base.join("library-before-merge.json");
            if !backup.exists() {
                before.save(&backup)?;
            }
            store.save(state.clone())?;
        } else if migrate {
            store.save(state.clone())?;
        }
        Ok((store, state))
    }
    pub fn save(&mut self, mut state: Library) -> Result<()> {
        let day = crate::library::now() / 86400;
        let works = std::mem::take(&mut state.collection.works);
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES (1,?1)",
            [serde_json::to_string(&state)?],
        )?;
        let mut next = HashMap::with_capacity(works.len());
        {
            let mut save = tx.prepare(
                "INSERT INTO works VALUES(?1,?2) ON CONFLICT(uid) DO UPDATE SET data=excluded.data",
            )?;
            for w in &works {
                if !self
                    .previous
                    .get(&w.uid)
                    .is_some_and(|old| Arc::ptr_eq(old, w))
                {
                    save.execute(params![w.uid, serde_json::to_string(w)?])?;
                }
                if next.insert(w.uid.clone(), w.clone()).is_some() {
                    return Err("Дубликат в библиотеке".into());
                }
            }
        }
        for uid in self.previous.keys().filter(|k| !next.contains_key(*k)) {
            tx.execute("DELETE FROM works WHERE uid=?1", [uid])?;
        }
        tx.commit()?;
        self.previous = next;
        if self.backup_day != day {
            let path = self.base.join(format!("library-backup-{}.json", day % 3));
            state.collection.works = works;
            state.portable().save(&path)?;
            self.backup_day = day;
        }
        Ok(())
    }
}

impl Library {
    pub fn portable(&self) -> Self {
        let mut copy = self.clone();
        copy.accounts.clear();
        copy.collection.downloads.saved.clear();
        copy.collection.tabs.clear();
        copy.collection.desktop_tabs.clear();
        copy.collection.tray = false;
        copy
    }
    pub fn merge_portable(&mut self, other: Self) -> usize {
        let before = self.collection.works.len();
        let mut ids = self
            .collection
            .works
            .iter()
            .map(|w| w.uid.clone())
            .collect::<std::collections::HashSet<_>>();
        for work in other.collection.works {
            if !ids.insert(work.uid.clone()) {
                continue;
            }
            self.collection.works.push(work);
        }
        for mark in other.history {
            if self.work(&mark.id).is_none() {
                self.work_mut(&mark.item()).status = Status::Reading;
            }
            self.history.push(mark);
        }
        for p in other.pins {
            if !self
                .pins
                .iter()
                .any(|b| b.matches(&p.id, &p.number, p.volume.as_deref(), p.page))
            {
                self.pins.push(p)
            }
        }
        for (day, n) in other.collection.activity {
            self.collection
                .activity
                .entry(day)
                .and_modify(|x| *x = (*x).max(n))
                .or_insert(n);
        }
        self.reconcile();
        self.collection.works.len().saturating_sub(before)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn edition(source: &str, slug: &str, number: &str, read: u64) -> Library {
        let mut state = Library::default();
        let mark = crate::reader::Bookmark {
            id: domain::MangaId {
                source: domain::SourceId::new(source),
                external_id: slug.into(),
            },
            title: "Лаки Мия!".into(),
            cover: None,
            number: number.into(),
            volume: Some("1".into()),
            page: 2,
            preferred: None,
            favorite: read == 0,
            kind: Some(if source == "mangabuff" {
                domain::MangaKind::Other(String::new())
            } else {
                domain::MangaKind::Manhwa
            }),
        };
        let w = state.work_mut(&mark.item());
        w.status = Status::Reading;
        w.watch = read > 0;
        w.last_read = read;
        w.offset = read as f32;
        w.folders.push(source.into());
        w.known = vec!["1".into(), number.into()];
        state.record(mark);
        state
    }

    #[test]
    fn sqlite_combines_existing_editions_and_keeps_both_positions() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut db, _) = Store::open(tmp.path()).unwrap();
        let mut old = edition("remanga", "lucky-mia", "18", 0);
        let buff = edition("mangabuff", "/manga/laki-miya", "49", 123);
        let uid = buff.collection.works[0].uid.clone();
        let remanga = old.history[0].id.clone();
        old.history.extend(buff.history);
        old.collection.works.extend(buff.collection.works);
        db.save(old).unwrap();
        drop(db);
        for _ in 0..2 {
            let (db, state) = Store::open(tmp.path()).unwrap();
            assert_eq!(state.collection.works.len(), 1);
            assert_eq!(db.previous.len(), 1);
            let w = state.work(&remanga).unwrap();
            assert_eq!(w.uid, uid);
            assert_eq!(w.item.kind, Some(domain::MangaKind::Manhwa));
            assert_eq!(w.offset, 123.);
            assert_eq!(w.known, ["1", "49", "18"]);
            assert_eq!(w.folders, ["mangabuff", "remanga"]);
            assert!(w.watch);
            assert_eq!(state.history.len(), 1);
            let latest = state.find(&remanga).unwrap();
            assert_eq!(latest.number, "49");
            assert!(latest.favorite);
            assert_eq!(state.pins.len(), 1);
            assert!(state.pins[0].matches(&remanga, "18", Some("1"), 2));
        }
        let backup = Library::read(&tmp.path().join("library-before-merge.json")).unwrap();
        assert_eq!(backup.collection.works.len(), 2);
        assert_eq!(backup.history.len(), 2);
    }

    #[test]
    fn linking_and_importing_editions_is_idempotent() {
        let mut state = edition("mangabuff", "/manga/laki-miya", "49", 123);
        let other = edition("remanga", "lucky-mia", "18", 0);
        let mut item = other.history[0].item();
        item.title = "лаки  мия".into();
        state.work_mut(&item).toggle_folder("Зима");
        assert_eq!(state.collection.works.len(), 1);
        assert_eq!(state.find(&item.id).unwrap().number, "49");
        for _ in 0..2 {
            assert_eq!(state.merge_portable(other.clone()), 0);
            assert_eq!(state.collection.works.len(), 1);
            assert_eq!(state.history.len(), 1);
            assert_eq!(state.pins.len(), 1);
            assert!(state.history[0].favorite);
            assert_eq!(state.collection.works[0].aliases.len(), 1);
        }
    }

    #[test]
    fn homonyms_and_ambiguous_matches_stay_separate() {
        let mut state = edition("a", "1", "1", 1);
        let mut item = state.history[0].item();
        item.year = Some(2019);
        item.original_title = Some("Original".into());
        state.work_mut(&item).item = item.clone();
        let mut other = item.clone();
        other.id.source = domain::SourceId::new("b");
        for case in 0..4 {
            let mut different = other.clone();
            match case {
                0 => different.year = Some(2020),
                1 => different.kind = Some(domain::MangaKind::Manga),
                2 => different.original_title = Some("Another".into()),
                _ => different.title.push_str(" 2"),
            }
            let mut copy = state.clone();
            copy.work_mut(&different);
            assert!(!copy.reconcile());
            assert_eq!(copy.collection.works.len(), 2);
        }
        item.id.external_id = "2".into();
        state.work_mut(&item);
        state.work_mut(&other);
        assert!(!state.reconcile());
        assert_eq!(state.collection.works.len(), 3);
    }

    #[test]
    fn personal_sections_respect_progress_subscriptions_and_hidden_types() {
        use crate::library::picks::Block::*;
        let mut lib = edition("a", "first", "17", 10);
        let seed = lib.history[0].item();
        let other = edition("b", "second", "18", 30).history[0].item();
        let w = lib.work_mut(&seed);
        w.unread = 20;
        w.fresh.push("18".into());
        for section in [Resume, Later, New, Stock] {
            assert_eq!(lib.picks_for(section, &[])[0].id, seed.id);
        }
        let external = [
            (Teams, seed.clone()),
            (Authors, other.clone()),
            (Authors, other.clone()),
        ];
        assert_eq!(lib.picks_for(Authors, &external).len(), 1);
        assert!(lib.picks_for(Teams, &external).is_empty());
        lib.attach(&seed, &other.id).unwrap();
        assert!(lib.picks_for(Authors, &external).is_empty());
        let w = lib.work_mut(&seed);
        w.status = Status::Finished;
        w.watch = false;
        for section in [Resume, Later, New, Stock] {
            assert!(lib.picks_for(section, &[]).is_empty());
        }
        lib.work_mut(&seed).status = Status::Reading;
        lib.filters.hidden.push("Манхва".into());
        assert!(lib.picks_for(Resume, &[]).is_empty());
    }

    #[test]
    fn splitting_preserves_progress_on_the_original_edition() {
        let mut lib = edition("a", "first", "17", 10);
        let original = lib.history[0].item();
        let other = edition("b", "second", "18", 30).history[0].item();
        lib.attach(&original, &other.id).unwrap();
        assert!(lib.detach(&other, &original.id));
        assert_eq!(lib.find(&original.id).unwrap().number, "17");
        assert_eq!(lib.work(&original.id).unwrap().offset, 10.);
        assert_eq!(lib.work(&other.id).unwrap().offset, 0.);
        assert!(lib.find(&other.id).is_none());
        assert!(!lib.reconcile());
        assert_eq!(lib.collection.works.len(), 2);
    }

    #[test]
    fn source_decisions_survive_restart_and_search() {
        let mut library = edition("a", "first", "17", 10);
        let seed = library.history[0].item();
        let other = edition("b", "second", "18", 30).history[0].item();
        let mut conflicting = other.clone();
        conflicting.id.external_id = "different".into();
        assert_eq!(
            library
                .group_results(&[seed.clone(), other.clone(), conflicting])
                .len(),
            3
        );
        let mut rows = [seed.clone(), other.clone()];
        assert_eq!(library.group_results(&rows).len(), 1);
        rows[1].title = "Другое название".into();
        assert_eq!(library.group_results(&rows).len(), 2);
        library.attach(&seed, &other.id).unwrap();
        assert_eq!(library.group_results(&rows).len(), 1);
        library.work_mut(&seed).priority = Some(crate::reader::Preference {
            source: other.id.source.clone(),
            team: None,
            branch: String::new(),
        });
        assert!(library.detach(&seed, &other.id));
        library.work_mut(&other);
        let tmp = tempfile::tempdir().unwrap();
        let (mut db, _) = Store::open(tmp.path()).unwrap();
        db.save(library).unwrap();
        drop(db);
        let (_, mut copy) = Store::open(tmp.path()).unwrap();
        assert_eq!(copy.collection.works.len(), 2);
        assert!(copy.work(&seed.id).unwrap().priority.is_none());
        assert_eq!(copy.group_results(&[seed.clone(), other.clone()]).len(), 2);
        let plan = copy.edition_plan(&other.id, std::slice::from_ref(&seed.id));
        assert!(plan.excluded.contains(&seed.id));
        assert!(!plan.direct.contains(&seed.id));
        copy.attach(&seed, &other.id).unwrap();
        assert_eq!(copy.collection.works.len(), 1);
        assert_eq!(copy.edition_plan(&seed.id, &[]).direct.len(), 2);
    }

    #[test]
    fn migrate_once_and_keep_portable_backups() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("library.json");
        let old = r#"[{"id":{"source":"test","external_id":"7"},"title":"Книга","number":"17","page":5,"favorite":true}]"#;
        std::fs::write(&path, old).unwrap();
        let (mut db, mut state) = Store::open(tmp.path()).unwrap();
        let mark = state.history[0].clone();
        let uid = state.work(&mark.id).unwrap().uid.clone();
        state.work_mut(&mark.item()).toggle_folder("Зима");
        state.pins.push(mark.clone());
        state.collection.activity.insert(123, 45);
        state.accounts.push(domain::SourceId::new("private"));
        let export = tmp.path().join("export.json");
        state.portable().save(&export).unwrap();
        let portable = Library::read(&export).unwrap();
        assert!(portable.accounts.is_empty());
        let mut destination = Library::default();
        assert_eq!(destination.merge_portable(portable.clone()), 1);
        assert_eq!(destination.merge_portable(portable), 0);
        assert_eq!(destination.pins.len(), 1);
        assert_eq!(destination.collection.activity[&123], 45);
        db.save(state).unwrap();
        drop(db);
        assert_eq!(std::fs::read_to_string(path).unwrap(), old);
        let (_, lib) = Store::open(tmp.path()).unwrap();
        assert_eq!(lib.pins[0].page, 5);
        let w = lib.work(&mark.id).unwrap();
        assert_eq!(w.uid, uid);
        assert_eq!(w.folders, ["Зима"]);
        assert_eq!(w.status, Status::Reading);
        assert!(lib.history[0].favorite);
    }
    #[test]
    fn never_replace_unreadable_history() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("library.json"), "oops").unwrap();
        assert!(Store::open(tmp.path()).is_err());
        assert!(Store::open(tmp.path()).is_err());
    }
}
