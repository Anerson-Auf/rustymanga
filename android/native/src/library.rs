use super::*;
use application::library::Status;

#[derive(uniffi::Record)]
pub struct WorkInfo {
    pub title: Title,
    pub aliases: Vec<String>,
    pub status: String,
    pub folders: Vec<String>,
    pub watch: bool,
    pub tags: Vec<String>,
    pub unread: i32,
    pub fresh: Vec<String>,
    pub offset: f32,
    pub last_read: i64,
    pub continuous: Option<bool>,
    pub score: Option<i32>,
    pub needs_rating_terms: bool,
    pub rating_only: bool,
    pub exclude_splits: bool,
    pub wait_for: i32,
}

#[derive(uniffi::Record)]
pub struct WorkEdit {
    pub status: String,
    pub folders: Vec<String>,
    pub watch: bool,
    pub continuous: Option<bool>,
}

#[derive(uniffi::Record)]
pub struct LocalChapter {
    pub number: String,
    pub volume: Option<String>,
    pub site: String,
    pub team: Option<String>,
}

#[derive(uniffi::Record)]
pub struct Mark {
    pub title: Title,
    pub number: String,
    pub volume: Option<String>,
    pub page: i32,
    pub favorite: bool,
}
#[derive(uniffi::Record)]
pub struct Shelf {
    pub works: Vec<WorkInfo>,
    pub history: Vec<Mark>,
    pub pins: Vec<Mark>,
    pub continuous: bool,
    pub desktop_tabs: Vec<Title>,
    pub dismissed: Vec<Title>,
    pub hide_dismissed: bool,
}

#[derive(uniffi::Record)]
pub struct Unlock {
    pub title: Title,
    pub volume: Option<String>,
    pub number: String,
    pub at: i64,
    pub team: String,
}
fn select_card(work: &mut application::library::Work, item: SearchResult) {
    if item
        .cover_url
        .as_deref()
        .is_none_or(|url| url.trim().is_empty())
    {
        return;
    }
    if work.item.id != item.id {
        let Some(alias) = work.aliases.iter_mut().find(|id| **id == item.id) else {
            return;
        };
        *alias = work.item.id.clone();
    }
    work.item = item;
}

impl Mobile {
    fn snapshot(&self, lib: &Library) -> Shelf {
        let cards: std::collections::HashMap<_, _> = lib
            .collection
            .works
            .iter()
            .flat_map(|work| work.ids().map(move |id| (id, &work.item)))
            .collect();
        let map = |b: &Bookmark| Mark {
            title: Title::from_item(
                cards
                    .get(&b.id)
                    .filter(|item| item.cover_url.as_deref().is_some_and(|url| !url.is_empty()))
                    .map_or_else(|| b.item(), |item| (*item).clone()),
                &self.registry,
            ),
            number: b.number.clone(),
            volume: b.volume.clone(),
            page: b.page as i32,
            favorite: b.favorite,
        };
        Shelf {
            works: lib
                .collection
                .works
                .iter()
                .map(|w| WorkInfo {
                    title: Title::from_item(w.item.clone(), &self.registry),
                    aliases: w
                        .aliases
                        .iter()
                        .map(|id| format!("{}:{}", id.source.as_str(), id.external_id))
                        .collect(),
                    status: w.status.label().into(),
                    folders: w.folders.clone(),
                    watch: w.watch,
                    tags: w.tags.clone(),
                    unread: w.unread as i32,
                    fresh: w.fresh.clone(),
                    offset: w.offset,
                    last_read: w.last_read as i64,
                    score: w.score().map(i32::from),
                    needs_rating_terms: w.needs_rating_terms(),
                    rating_only: w.rating_only(),
                    exclude_splits: w.exclude_splits,
                    wait_for: if w.waiting() { w.wait_for as i32 } else { 0 },
                    continuous: w.reader.as_ref().map(|r| r.continuous),
                })
                .collect(),
            history: lib.history.iter().map(map).collect(),
            pins: lib
                .pins
                .iter()
                .map(|b| Mark {
                    title: Title::from_item(b.item(), &self.registry),
                    ..map(b)
                })
                .collect(),
            continuous: lib.continuous,
            desktop_tabs: lib
                .collection
                .desktop_tabs
                .iter()
                .map(|t| Title::from_item(t.clone(), &self.registry))
                .collect(),
            dismissed: lib
                .collection
                .dismissed
                .iter()
                .map(|t| Title::from_item(t.clone(), &self.registry))
                .collect(),
            hide_dismissed: lib.collection.hide_dismissed,
        }
    }
    pub(crate) fn change(&self, op: impl FnOnce(&mut Library)) -> Result<Shelf, Failure> {
        let mut state = self.library.lock().map_err(|_| Failure::Storage)?;
        let mut next = state.1.clone();
        op(&mut next);
        state.0.save(next.clone()).map_err(|_| Failure::Storage)?;
        state.1 = next;
        Ok(self.snapshot(&state.1))
    }
}
#[uniffi::export]
impl Mobile {
    pub fn restore_cards(&self, titles: Vec<Title>) -> Result<Shelf, Failure> {
        self.change(|lib| {
            for title in titles {
                let item = title.item();
                if let Some(work) = lib.work(&item.id)
                    && work.item.id == item.id
                    && work
                        .item
                        .cover_url
                        .as_deref()
                        .is_none_or(|url| url.trim().is_empty())
                {
                    select_card(lib.work_mut(&item), item);
                }
            }
        })
    }

    pub fn set_exclude_splits(
        &self,
        title: Title,
        enabled: bool,
        volume: Option<Arc<Volume>>,
    ) -> Result<Shelf, Failure> {
        let item = title.item();
        self.change(|lib| {
            lib.work_mut(&item).exclude_splits = enabled;
            if let Some(volume) = volume.filter(|v| v.title.item().id == item.id) {
                lib.track(&item, &volume.book);
            }
        })
    }

    pub fn read_through(&self, volume: Arc<Volume>) -> Result<Option<i32>, Failure> {
        let item = volume.title.item();
        let state = self.library.lock().map_err(|_| Failure::Storage)?;
        Ok(state
            .1
            .work(&item.id)
            .and_then(|work| work.read_through_index(&volume.book))
            .map(|index| index as i32))
    }

    pub fn set_wait(
        &self,
        title: Title,
        count: i32,
        volume: Option<Arc<Volume>>,
    ) -> Result<Shelf, Failure> {
        let item = title.item();
        let count = usize::try_from(count).map_err(|_| Failure::Unavailable)?;
        self.change(|lib| {
            if count > 0
                && let Some(v) = volume.filter(|v| v.title.item().id == item.id)
            {
                lib.track(&item, &v.book);
            }
            lib.work_mut(&item).set_wait(count);
        })
    }

    pub fn calendar(&self) -> Result<Vec<Unlock>, Failure> {
        let lib = self.library.lock().map_err(|_| Failure::Storage)?.1.clone();
        Ok(lib
            .calendar()
            .into_iter()
            .map(|(item, opening)| Unlock {
                title: Title::from_item(item, &self.registry),
                volume: opening.volume,
                number: opening.number,
                at: opening.at,
                team: opening.team,
            })
            .collect())
    }

    pub fn dismiss(
        &self,
        title: Title,
        editions: Vec<Title>,
        volume: Option<Arc<Volume>>,
    ) -> Result<Shelf, Failure> {
        let item = title.item();
        let mut aliases: Vec<_> = editions.into_iter().map(|t| t.item().id).collect();
        if let Some(v) = volume.filter(|v| v.title.item().id == item.id) {
            for id in v
                .book
                .chapters
                .iter()
                .flat_map(|row| row.editions.iter().map(|e| &e.chapter.manga_id))
            {
                if !id.external_id.is_empty() && !aliases.contains(id) {
                    aliases.push(id.clone());
                }
            }
        }
        self.change(|lib| lib.dismiss(&item, aliases))
    }

    pub fn restore_dismissed(&self, title: Title) -> Result<Shelf, Failure> {
        self.change(|lib| lib.restore_dismissed(&title.item().id))
    }

    pub fn set_hide_dismissed(&self, hide: bool) -> Result<Shelf, Failure> {
        self.change(|lib| lib.collection.hide_dismissed = hide)
    }

    pub fn dismissed_keys(&self, titles: Vec<Title>) -> Result<Vec<String>, Failure> {
        let lib = self.library.lock().map_err(|_| Failure::Storage)?.1.clone();
        Ok(titles
            .iter()
            .filter(|t| lib.dismissed(&t.item()))
            .map(|t| format!("{}:{}", t.site, t.slug))
            .collect())
    }

    pub fn edit_work(&self, title: Title, edit: WorkEdit) -> Result<Shelf, Failure> {
        let status = Status::ALL
            .into_iter()
            .find(|s| s.label() == edit.status)
            .ok_or(Failure::Storage)?;
        self.change(|lib| {
            let item = title.item();
            let w = lib.work_mut(&item);
            select_card(w, item);
            w.status = status;
            w.watch = edit.watch;
            if !w.watch {
                w.set_wait(0);
                w.fresh.clear();
            }
            w.folders.clear();
            for name in edit.folders {
                if !w
                    .folders
                    .iter()
                    .any(|v| v.eq_ignore_ascii_case(name.trim()))
                {
                    w.toggle_folder(&name);
                }
            }
            w.reader = edit
                .continuous
                .map(|continuous| application::library::ReaderOptions {
                    continuous,
                    ..Default::default()
                });
        })
    }
    pub fn inspect_book(&self, volume: Arc<Volume>, tags: Vec<String>) -> Result<Shelf, Failure> {
        self.change(|lib| {
            let item = volume.title.item();
            lib.track(&item, &volume.book);
            if !tags.is_empty() {
                lib.work_mut(&item).tags = tags;
            }
        })
    }
    pub fn local_volume(&self, title: Title, saved: Vec<LocalChapter>) -> Arc<Volume> {
        let chapters = saved
            .into_iter()
            .map(|row| {
                let translation = domain::Translation {
                    team: row.team,
                    external_id: String::new(),
                    access: domain::Access::Open,
                };
                let chapter = Arc::new(domain::Chapter {
                    manga_id: MangaId {
                        source: SourceId::new(row.site),
                        external_id: String::new(),
                    },
                    external_id: String::new(),
                    title: None,
                    volume: row.volume.clone(),
                    number: row.number.clone(),
                    translations: vec![translation.clone()],
                });
                reader::Entry {
                    number: row.number,
                    volume: row.volume,
                    editions: vec![reader::Edition {
                        chapter,
                        translation,
                    }],
                }
            })
            .collect();
        Arc::new(Volume {
            title,
            book: Book {
                chapters,
                ..Default::default()
            },
        })
    }
    pub fn mode(&self, continuous: bool) -> Result<Shelf, Failure> {
        self.change(|lib| lib.continuous = continuous)
    }
    pub fn shelf(&self) -> Result<Shelf, Failure> {
        Ok(self.snapshot(&self.library.lock().map_err(|_| Failure::Storage)?.1))
    }
    pub fn favorite(&self, title: Title) -> Result<Shelf, Failure> {
        let item = title.item();
        self.change(|lib| {
            if let Some(b) = lib.find(&item.id) {
                let id = b.id.clone();
                if let Some(b) = lib.history.iter_mut().find(|b| b.id == id) {
                    b.favorite = !b.favorite;
                    if !b.favorite && b.number.is_empty() {
                        lib.history.retain(|b| b.id != id);
                    }
                }
            } else {
                lib.record(Bookmark {
                    id: item.id,
                    title: item.title,
                    cover: item.cover_url,
                    number: String::new(),
                    volume: None,
                    page: 0,
                    preferred: None,
                    favorite: true,
                    kind: item.kind,
                });
            }
        })
    }

    pub fn progress(
        &self,
        volume: Arc<Volume>,
        index: i32,
        edition: i32,
        page: i32,
        offset: f32,
        pin: bool,
    ) -> Result<Shelf, Failure> {
        let item = volume.title.item();
        let chapter = volume
            .book
            .chapters
            .get(index as usize)
            .ok_or(Failure::Unavailable)?;
        let selected = chapter
            .editions
            .get(edition as usize)
            .ok_or(Failure::Unavailable)?;
        if page < 0 || !offset.is_finite() {
            return Err(Failure::Unavailable);
        }
        self.change(|lib| {
            let previous = lib.find(&item.id);
            let mark = Bookmark {
                id: item.id.clone(),
                title: item.title.clone(),
                cover: item.cover_url.clone(),
                kind: item.kind.clone(),
                number: chapter.number.clone(),
                volume: chapter.volume.clone(),
                page: page as usize,
                preferred: Some(selected.identity()),
                favorite: previous.is_some_and(|b| b.favorite),
            };
            let offline = selected.chapter.external_id.is_empty()
                && selected.chapter.manga_id.external_id.is_empty();
            if !offline
                && previous.is_none_or(|b| b.number != mark.number || b.volume != mark.volume)
            {
                lib.track(&item, &volume.book);
            }
            let remaining = lib.work(&item.id).map(|w| w.unread);
            lib.track_page(
                &item,
                &volume.book,
                index as usize,
                page as usize,
                offset.clamp(0., 1.),
            );
            if offline && let Some(count) = remaining {
                lib.work_mut(&item).unread = count;
            }
            if pin {
                if let Some(i) = lib.pins.iter().position(|b| {
                    b.matches(&item.id, &mark.number, mark.volume.as_deref(), mark.page)
                }) {
                    lib.pins.remove(i);
                } else {
                    lib.pins.insert(0, mark.clone());
                }
            }
            let work = lib.work_mut(&item);
            if work
                .item
                .cover_url
                .as_deref()
                .is_none_or(|url| url.is_empty())
            {
                select_card(work, item);
            }
            lib.record(mark);
        })
    }
}
