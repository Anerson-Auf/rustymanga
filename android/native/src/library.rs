use super::*;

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
    pub history: Vec<Mark>,
    pub pins: Vec<Mark>,
    pub continuous: bool,
}
impl Mobile {
    fn snapshot(&self, lib: &Library) -> Shelf {
        let map = |b: &Bookmark| Mark {
            title: Title::from_item(b.item(), &self.registry),
            number: b.number.clone(),
            volume: b.volume.clone(),
            page: b.page as i32,
            favorite: b.favorite,
        };
        Shelf {
            history: lib.history.iter().map(map).collect(),
            pins: lib.pins.iter().map(map).collect(),
            continuous: lib.continuous,
        }
    }
    fn change(&self, op: impl FnOnce(&mut Library)) -> Result<Shelf, Failure> {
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
        continuous: bool,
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
        if page < 0 {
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
            if previous.is_none_or(|b| b.number != mark.number || b.volume != mark.volume) {
                lib.track(&item, &volume.book);
            }
            lib.continuous = continuous;
            lib.track_page(&item, &volume.book, index as usize, page as usize, 0.);
            if pin {
                if let Some(i) = lib.pins.iter().position(|b| {
                    b.matches(&item.id, &mark.number, mark.volume.as_deref(), mark.page)
                }) {
                    lib.pins.remove(i);
                } else {
                    lib.pins.insert(0, mark.clone());
                }
            }
            lib.record(mark);
        })
    }
}
