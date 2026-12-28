use super::*;
impl Shell {
    pub fn home(&mut self, page: u32, cx: &mut Cx) {
        self.load_terms(cx);
        self.loading = true;
        let shelves = self.shelves.is_empty();
        let proxy = self.connection.routes.get("remanga").cloned();
        self.home_job = Some(self.run(
            cx,
            async move {
                let provider = ReMangaSource::routed(proxy.as_deref()).ok()?;
                let rows = async {
                    let mut rows = vec![];
                    if shelves {
                        for id in [26, 20, 35, 22] {
                            if let Ok(s) = provider.shelf(id).await {
                                rows.push(s)
                            }
                        }
                    }
                    rows
                };
                Some(tokio::join!(rows, provider.collections(page)))
            },
            move |s, data, cx| {
                s.loading = false;
                if let Some((rows, collections)) = data {
                    if shelves {
                        s.shelves = rows
                    }
                    if let Ok((list, more)) = collections {
                        if page == 1 {
                            s.collections.clear()
                        }
                        s.collections.extend(list);
                        s.collection_page = page;
                        s.has_more = more;
                    }
                }
                if s.active.is_none() && matches!(s.section, Section::Home | Section::Collections) {
                    s.refresh_covers(cx)
                }
            },
        ));
    }
    pub fn open_shelf(&mut self, index: usize, collection: bool, cx: &mut Cx) {
        self.landing.range = None;
        self.shelf_job = None;
        let Some(mut data) = (if collection {
            self.collections.get(index)
        } else {
            self.shelves.get(index)
        })
        .cloned() else {
            return;
        };
        let id = data.id;
        if collection {
            data.titles.clear();
            let proxy = self.connection.routes.get("remanga").cloned();
            self.shelf_job = Some(self.run(
                cx,
                async move {
                    ReMangaSource::routed(proxy.as_deref())
                        .ok()?
                        .collection(id)
                        .await
                        .ok()
                },
                |s, shelf, cx| {
                    s.shelf_job = None;
                    if shelf.is_some() {
                        s.shelf = shelf
                    }
                    if s.section == Section::Shelf && s.active.is_none() {
                        s.refresh_covers(cx)
                    }
                },
            ));
        } else {
            // Only built-in navigation headings are localized, never collection titles.
            data.name = i18n::shelf_name(&data.name).to_owned();
        }
        self.shelf = Some(data);
        self.switch(Section::Shelf, cx);
    }
    pub fn allowed(&self, item: &SearchResult) -> bool {
        self.library.filters.allows(item.kind.as_ref())
    }
    pub fn visible_collections(&self) -> impl Iterator<Item = (usize, &Shelf, &SearchResult)> {
        self.collections
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((i, s, s.titles.iter().find(|t| self.allowed(t))?)))
    }
    fn marks(&self) -> impl Iterator<Item = &Bookmark> {
        let list = if self.section == Section::Pins {
            &self.library.pins
        } else {
            &self.library.history
        };
        list.iter().filter(|m| {
            (self.section != Section::Favorites || m.favorite) && self.books.matches(&m.title)
        })
    }
    pub fn mark(&self, i: usize) -> Option<&Bookmark> {
        self.marks().nth(self.offset + i)
    }
    pub fn list(&self) -> Vec<SearchResult> {
        if let Some(t) = self.tab() {
            return vec![t.seed.clone()];
        }
        match self.section {
            Section::Home => self.home_covers(),
            Section::Collections => self
                .visible_collections()
                .skip(self.offset)
                .take(self.per_page)
                .map(|(_, _, t)| t.clone())
                .collect(),
            Section::Picks if self.books.personal.overview() => self.books.personal.visible_cards(),
            Section::Calendar
            | Section::Dismissed
            | Section::News
            | Section::Library
            | Section::Picks
            | Section::Interests => self
                .books
                .rows
                .iter()
                .skip(self.offset)
                .take(self.per_page)
                .cloned()
                .collect(),
            Section::Catalog | Section::Shelf => self
                .entries()
                .skip(self.offset)
                .take(self.per_page)
                .cloned()
                .collect(),
            _ => self
                .marks()
                .skip(self.offset)
                .take(self.per_page)
                .map(Bookmark::item)
                .collect(),
        }
    }
    fn entries(&self) -> impl Iterator<Item = &SearchResult> {
        let entries = if self.section == Section::Shelf {
            self.shelf.as_ref().map_or(&[][..], |s| s.titles.as_slice())
        } else {
            self.results.as_slice()
        };
        entries.iter().filter(|t| {
            self.allowed(t)
                && (!(self.section == Section::Catalog
                    && (self.library.collection.hide_dismissed || self.landing.similar.is_some()))
                    || !self.library.dismissed(t))
        })
    }
    pub fn count(&self) -> usize {
        match self.section {
            Section::Calendar
            | Section::Dismissed
            | Section::News
            | Section::Library
            | Section::Picks
            | Section::Interests => self.books.rows.len(),
            Section::Catalog | Section::Shelf => self.entries().count(),
            Section::Collections => self.visible_collections().count(),
            _ => self.marks().count(),
        }
    }
    pub fn switch(&mut self, section: Section, cx: &mut Cx) {
        self.saved_open = false;
        self.editions.cancel();
        self.picker.open = false;
        if section == Section::Catalog && self.results.is_empty() && self.pending == 0 {
            self.search_current(self.query.clone(), 1, cx);
            return;
        }
        self.active = None;
        self.menu = None;
        self.offline.select = None;
        if self.section == Section::Catalog {
            self.catalog_offset = self.offset;
        }
        self.section = section;
        if section == Section::Interests {
            self.request_interests(cx);
        } else {
            self.books.interests = Default::default();
        }
        self.books.editor = None;
        if section == Section::Picks {
            self.books.personal.detail = None;
            self.books.personal.editing = false;
            self.request_picks(cx)
        }
        self.rebuild_list();
        self.offset = if section == Section::Catalog {
            self.catalog_offset.min(self.count().saturating_sub(1)) / self.per_page * self.per_page
        } else {
            0
        };
        self.clear_page();
        self.refresh_covers(cx);
        cx.notify()
    }
    pub fn filter(&mut self, name: &str, cx: &mut Cx) {
        let hidden = &mut self.library.filters.hidden;
        if hidden.iter().any(|h| h == name) {
            hidden.retain(|h| h != name)
        } else {
            hidden.push(name.to_owned())
        }
        self.persist(cx);
        self.queries.clear();
        self.search_id += 1;
        self.editions.reset();
        self.results.clear();
        self.pending = 0;
        self.offset = 0;
        self.rebuild_list();
        if self.section == Section::Catalog {
            let open = self.picker.open;
            self.search_current(self.query.clone(), 1, cx);
            self.picker.open = open;
        } else {
            self.refresh_covers(cx)
        }
    }
    pub fn open_pin(&mut self, pin: Bookmark, cx: &mut Cx) {
        self.open(pin.item(), cx);
        let Some(id) = self.active else { return };
        let t = self.tab_mut(id).unwrap();
        t.jump = Some(pin);
        self.jump_to_pin(id, cx)
    }
    pub fn jump_to_pin(&mut self, id: usize, cx: &mut Cx) {
        let active = self.active == Some(id);
        let Some(t) = self.tab_mut(id) else { return };
        if t.session == Session::TrialPending {
            if !active || t.discovering {
                return;
            }
            let Some(book) = t.book.as_ref() else {
                return;
            };
            t.session = Session::Trial;
            if let Some(index) = book
                .chapters
                .iter()
                .enumerate()
                .position(|(i, c)| c.accessible() && !t.rows.parents.contains_key(&i))
            {
                self.read(index, None, false, cx);
            } else if t.error.is_none() {
                t.error = Some(
                    tr!(
                        "No chapters available to sample",
                        "Нет доступных глав для пробы"
                    )
                    .into(),
                );
            }
            return;
        }
        let (Some(mark), Some(book)) = (&t.jump, &t.book) else {
            return;
        };
        let Some(idx) = book
            .chapters
            .iter()
            .position(|c| c.number == mark.number && c.volume == mark.volume)
        else {
            if !t.discovering {
                t.error = Some(
                    tr!(
                        "The bookmarked chapter is currently unavailable",
                        "Глава из закладки сейчас недоступна"
                    )
                    .into(),
                );
                t.jump = None
            }
            return;
        };
        if t.discovering && t.rows.exclude {
            return;
        }
        if t.discovering
            && mark.preferred.as_ref().is_some_and(|pref| {
                !book.chapters[idx]
                    .editions
                    .iter()
                    .any(|v| &v.identity() == pref)
            })
        {
            return;
        }
        if self.active == Some(id) {
            let t = self.tab_mut(id).unwrap();
            let mark = t.jump.take().unwrap();
            t.reading = None;
            let (idx, page) = t.rows.resume(idx, mark.page);
            t.chapter = idx;
            t.page = page;
            t.preferred = mark.preferred;
            self.read(idx, None, true, cx)
        }
    }
}
