use super::*;

impl Shell {
    pub(super) fn run<T: Send + 'static>(
        &self,
        cx: &mut Cx,
        future: impl Future<Output = T> + Send + 'static,
        finish: impl FnOnce(&mut Shell, T, &mut Cx) + 'static,
    ) -> Job {
        let task = self.runtime.spawn(future);
        let job = Job(task.abort_handle(), Arc::new(()));
        let alive = Arc::downgrade(&job.1);
        cx.spawn(async move |weak, cx| {
            if let Ok(value) = task.await
                && alive.upgrade().is_some()
            {
                let _ = weak.update(cx, |this, cx| {
                    finish(this, value, cx);
                    cx.notify()
                });
            }
        })
        .detach();
        job
    }
    pub fn search(&mut self, q: String, batch: u32, cx: &mut Cx) {
        self.credit = None;
        self.landing.similar = None;
        self.search_current(q, batch, cx)
    }
    pub fn search_current(&mut self, q: String, batch: u32, cx: &mut Cx) {
        self.saved_open = false;
        self.active = None;
        self.menu = None;
        if self.credit.is_some() || !q.trim().is_empty() || self.picker.applied.is_empty() {
            self.landing.similar = None;
        }
        if batch == 1 {
            self.landing.catalog_scroll = ScrollHandle::new();
        }
        self.clear_page();
        self.picker.open = false;
        self.section = Section::Catalog;
        self.queries.clear();
        self.search_id += 1;
        let generation = self.search_id;
        self.query = q.trim().to_owned();
        self.batch = batch;
        if batch == 1 {
            self.editions.reset();
            self.results.clear();
            self.offset = 0
        }
        self.failed.clear();
        self.pending = 0;
        self.more = false;
        let query = application::catalog::Query {
            title: self.query.clone(),
            credit: self.credit.clone(),
            facets: self.picker.applied.clone(),
            ..Default::default()
        };
        if query.credit.is_none()
            && (self.library.filters.sort == Sort::Updated || !query.facets.is_empty())
        {
            let feed = self.editions.feed.take().unwrap_or_else(|| {
                application::timeline::Feed::new(
                    &self.registry,
                    query,
                    self.library.filters.clone(),
                    self.picker.flexible,
                )
            });
            self.catalog_batch(feed, generation, 0, cx);
            self.refresh_covers(cx);
            cx.notify();
            return;
        }
        for source in self.registry.iter() {
            let filters = self.library.filters.clone();
            if !query.supported(source.as_ref(), &filters) {
                continue;
            }
            let source = source.clone();
            let name = source.id().as_str().to_owned();
            self.pending += 1;
            let q = query.clone();
            let job = self.run(
                cx,
                async move {
                    q.fetch(source.as_ref(), &filters, batch)
                        .await
                        .map_err(|err| err.is::<sources::mangalib::RateLimited>())
                },
                move |s, page, cx| {
                    if generation != s.search_id {
                        return;
                    }
                    s.pending -= 1;
                    let old_count = s.results.len();
                    if let Ok(page) = page {
                        s.more |= page.has_next;
                        s.editions.append(page.results);
                        s.regroup();
                        s.verify_editions(cx);
                    } else {
                        s.failed.push(if matches!(page, Err(true)) {
                            format_ui!("{name} · rate limit reached", "{name} · лимит запросов")
                        } else {
                            name
                        })
                    }
                    if s.section == Section::Catalog
                        && s.pending == 0
                        && s.offset >= s.results.len()
                        && s.offset > 0
                    {
                        s.offset = s.results.len().saturating_sub(1) / s.per_page * s.per_page;
                    }
                    if s.active.is_none()
                        && s.section == Section::Catalog
                        && (old_count < s.offset + s.per_page || s.covers.is_empty())
                    {
                        s.refresh_covers(cx)
                    }
                },
            );
            self.queries.push(job)
        }
        self.refresh_covers(cx);
        cx.notify()
    }
    pub(crate) fn catalog_batch(
        &mut self,
        mut feed: application::timeline::Feed,
        generation: usize,
        empty: u8,
        cx: &mut Cx,
    ) {
        self.pending = 1;
        let limit = (self.offset + self.per_page)
            .saturating_sub(self.results.len())
            .clamp(1, if self.results.is_empty() { 3 } else { 6 });
        let job = self.run(
            cx,
            async move {
                let batch = feed.next(limit).await;
                (feed, batch)
            },
            move |s, (feed, batch), cx| {
                if generation != s.search_id {
                    return;
                }
                s.pending = 0;
                s.more = batch.more;
                s.failed = batch.failed;
                s.editions.skipped = batch.skipped;
                let old = s.results.len();
                s.editions.append(batch.results);
                s.regroup();
                s.verify_editions(cx);
                let empty = if old == s.results.len() { empty + 1 } else { 0 };
                s.queries.clear();
                if s.section == Section::Catalog
                    && s.more
                    && s.results.len() < s.offset + s.per_page
                    && empty < 2
                {
                    s.catalog_batch(feed, generation, empty, cx);
                } else {
                    s.editions.feed = Some(feed);
                    if s.section == Section::Catalog && s.offset >= s.results.len() && s.offset > 0
                    {
                        s.offset = s.results.len().saturating_sub(1) / s.per_page * s.per_page;
                    }
                }
                if s.active.is_none() && s.section == Section::Catalog {
                    s.refresh_covers(cx)
                }
            },
        );
        self.queries.push(job);
    }
    pub fn clear_covers(&mut self) {
        self.preview.dismiss();
        self.cover_jobs.clear();
        if let Some((image, _)) = self.backdrop.take() {
            self.trash.push(image.image)
        }
        self.cover_rev += 1;
        self.trash
            .extend(self.covers.drain().map(|(_, t)| t.poster.image));
    }
    pub fn refresh_covers(&mut self, cx: &mut Cx) {
        let mut previous = std::mem::take(&mut self.covers);
        self.clear_covers();
        let rev = self.cover_rev;
        let mut seen = std::collections::HashSet::new();
        let hero = (self.section == Section::Home && self.active.is_none())
            .then(|| self.hero_id())
            .flatten();
        for item in self.list() {
            let Some(url) = item.cover_url.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            if !seen.insert(item.id.clone()) {
                continue;
            }
            let background = hero.as_ref() == Some(&item.id)
                || (self.active.is_some() && self.library.collection.backdrop);
            if previous.get(&item.id).is_some_and(|c| c.url == url)
                && let Some(c) = previous.remove(&item.id)
            {
                self.covers.insert(item.id.clone(), c);
                if !background {
                    continue;
                }
            }
            let key = url.clone();
            let Some(source) = self.registry.get(&item.id.source) else {
                continue;
            };
            let engine = self.images.clone();
            let job = self.run(
                cx,
                async move {
                    engine
                        .load_with(&url, source.referer(), 400, Priority::Cover, move |img| {
                            let backdrop = background.then(|| view::tabs::make_background(&img));
                            (texture(img), backdrop)
                        })
                        .await
                        .ok()
                        .flatten()
                },
                move |s, img, _| {
                    if s.cover_rev == rev
                        && let Some(t) = img
                    {
                        if t.1.is_some() {
                            s.backdrop = t.1
                        }
                        if let Some(old) = s.covers.insert(
                            item.id,
                            Cover {
                                url: key,
                                poster: t.0,
                            },
                        ) {
                            s.trash.push(old.poster.image)
                        }
                    }
                },
            );
            self.cover_jobs.push(job);
        }
        self.trash
            .extend(previous.into_values().map(|c| c.poster.image));
    }
    pub fn open(&mut self, seed: SearchResult, cx: &mut Cx) {
        if let Some(index) = self.ensure_tab(seed, cx) {
            self.activate(self.tabs[index].id, cx);
        } else {
            self.switch(Section::Downloads, cx);
        }
    }

    pub(super) fn open_background(&mut self, seed: SearchResult, cx: &mut Cx) {
        if let Some(index) = self.ensure_tab(seed, cx) {
            self.tab_scroll.scroll_to_item(index);
            self.persist(cx);
        } else {
            cx.notify();
        }
    }

    fn ensure_tab(&mut self, seed: SearchResult, cx: &mut Cx) -> Option<usize> {
        self.make_tab(seed, Session::Normal, cx)
    }

    pub(super) fn temporary_tab(&mut self, seed: SearchResult, session: Session, cx: &mut Cx) {
        self.menu = None;
        self.preview.dismiss();
        if let Some(index) = self.make_tab(seed, session, cx) {
            self.activate(self.tabs[index].id, cx);
        }
    }

    pub(super) fn keep_reading(&mut self, cx: &mut Cx) {
        let Some(t) = self.tab().filter(|t| t.session.temporary()) else {
            return;
        };
        let (id, seed, reading) = (t.id, t.seed.clone(), t.reading.is_some());
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.session == Session::Normal && t.seed.id == seed.id)
        {
            let previous = self.tabs.remove(i);
            self.tab_mut(id).unwrap().fixed = previous.fixed;
            self.tabs.sort_by_key(|t| !t.fixed);
        }
        self.tab_mut(id).unwrap().session = Session::Normal;
        self.library.link_existing(&seed);
        self.queue_account_sync(cx);
        if reading {
            self.record(false, cx);
        }
        self.persist(cx);
    }

    fn make_tab(&mut self, seed: SearchResult, session: Session, cx: &mut Cx) -> Option<usize> {
        if let Some(index) = self
            .tabs
            .iter()
            .position(|t| t.seed.id == seed.id && t.session == session)
        {
            return Some(index);
        }
        let source = self.registry.get(&seed.id.source)?;
        self.serial += 1;
        let id = self.serial;
        let registry = self.registry.clone();
        let selected = seed.clone();
        if !session.temporary() {
            self.library.link_existing(&seed);
        }
        let plan = self
            .library
            .edition_plan(&seed.id, self.editions.ids(&seed.id));
        let slug = seed.id.external_id.clone();
        let info = self.run(
            cx,
            async move { source.get_info(&slug).await.ok() },
            move |s, info, cx| {
                let mut enriched = false;
                if let Some(t) = s.tabs.iter_mut().find(|t| t.id == id) {
                    if !t.session.temporary()
                        && let Some(info) = info.as_ref()
                        && s.library.work(&t.seed.id).is_some()
                    {
                        let work = s.library.work_mut(&t.seed);
                        enriched = work.needs_rating_terms();
                        if work.rating_only() {
                            if enriched {
                                work.fill_rating_terms(
                                    &info
                                        .genres
                                        .iter()
                                        .map(|g| g.name.clone())
                                        .collect::<Vec<_>>(),
                                    &info.tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
                                );
                            }
                        } else {
                            work.describe(info);
                        }
                        enriched &= !work.needs_rating_terms();
                    }
                    t.info = info;
                }
                if enriched {
                    s.ratings_changed(cx);
                }
            },
        );
        let (tx, mut rx) = tokio::sync::watch::channel(None::<Arc<Book>>);
        cx.spawn(async move |view, cx| {
            while rx.changed().await.is_ok() {
                let Some(book) = rx.borrow_and_update().clone() else {
                    continue;
                };
                if !view
                    .update(cx, |s, cx| {
                        if !s.tab_mut(id).is_some_and(|t| t.discovering) {
                            return false;
                        }
                        s.install(id, book, true);
                        s.jump_to_pin(id, cx);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        let chapters = self.run(
            cx,
            async move {
                collect_sources(registry, &selected, None, &plan, |book| {
                    let _ = tx.send(Some(Arc::new(book)));
                })
                .await
            },
            move |s, book, cx| {
                s.install(id, Arc::new(book), false);
                s.persist(cx);
                s.jump_to_pin(id, cx)
            },
        );
        let mark = self.library.find(&seed.id);
        let preferred = self
            .library
            .work(&seed.id)
            .and_then(|w| w.priority.clone())
            .or_else(|| mark.and_then(|m| m.preferred.clone()));
        self.tabs.push(Tab {
            id,
            session,
            seed,
            book: None,
            discovering: true,
            info: None,
            all_credits: false,
            show_closed: false,
            rows: ChapterRows::default(),
            archive: None,
            fixed: false,
            suspended: false,
            reopen: false,
            chapter: 0,
            reading: None,
            page: if session.temporary() {
                0
            } else {
                mark.map_or(0, |m| m.page)
            },
            jump: None,
            private: false,
            denied: None,
            preferred,
            error: None,
            busy: false,
            rev: 0,
            _info_job: Some(info),
            discovery_job: Some(chapters),
            load: None,
            scroll: UniformListScrollHandle::new(),
            viewport: ScrollHandle::new(),
            y: 0.,
            x: 0.,
        });
        if !session.temporary() {
            self.queue_account_sync(cx);
        }
        Some(self.tabs.len() - 1)
    }

    pub fn retry_chapters(&mut self, id: usize, cx: &mut Cx) {
        let registry = self.registry.clone();
        let Some(t) = self.tab_mut(id) else {
            return;
        };
        let Some(prior) = t.book.clone() else {
            return;
        };
        if t.discovering || prior.unavailable.is_empty() {
            return;
        }
        t.discovering = true;
        let seed = t.seed.clone();
        let plan = self
            .library
            .edition_plan(&seed.id, self.editions.ids(&seed.id));
        let job = self.run(
            cx,
            async move { collect_sources(registry, &seed, Some(prior), &plan, |_| {}).await },
            move |s, book, cx| {
                s.install(id, Arc::new(book), false);
                s.persist(cx);
                s.jump_to_pin(id, cx);
            },
        );
        let tab = self.tab_mut(id).unwrap();
        tab.discovery_job = Some(job);
        cx.notify();
    }
    fn install(&mut self, id: usize, book: Arc<Book>, partial: bool) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if !partial
            && !t.session.temporary()
            && self
                .library
                .work(&t.seed.id)
                .is_some_and(|w| !w.rating_only())
        {
            self.library.track(&t.seed, &book);
        }
        let mark = self
            .library
            .find(&t.seed.id)
            .filter(|_| !t.session.temporary());
        let saved = mark.and_then(|m| {
            book.chapters
                .iter()
                .position(|ch| ch.number == m.number && ch.volume == m.volume)
        });
        let rows = ChapterRows::new(
            &book,
            self.library
                .work(&t.seed.id)
                .is_some_and(|w| w.exclude_splits),
        );
        let mut index = saved
            .or_else(|| rows.visible(false).and_then(|r| r.first().copied()))
            .unwrap_or(0);
        if let (Some(prior), Some(r)) = (&t.book, &mut t.reading) {
            let Some((row, col)) = book.locate(&prior.chapters[t.chapter].editions[r.edition])
            else {
                return;
            };
            index = row;
            r.edition = col;
        } else if let Some(m) = mark {
            (index, t.page) = rows.resume(index, if saved.is_some() { m.page } else { 0 });
        }
        t.rows = rows;
        if index > 0
            && (t.book.is_none() || (saved.is_some() && t.chapter != index && t.reading.is_none()))
        {
            t.scroll
                .scroll_to_item(t.row_position(index), ScrollStrategy::Center)
        }
        t.discovering = partial;
        t.chapter = index;
        if book.chapters.is_empty() {
            t.error = Some(
                tr!(
                    "Chapters unavailable. Try loading them again.",
                    "Главы недоступны. Повторите загрузку."
                )
                .into(),
            )
        }
        t.book = Some(book);
    }
    pub(super) fn toggle_splits(&mut self, id: usize, cx: &mut Cx) {
        let Some(t) = self
            .tab()
            .filter(|t| t.id == id && t.archive.is_none() && !t.session.temporary())
        else {
            return;
        };
        let Some(book) = t.book.clone() else { return };
        let (seed, enabled, partial) = (t.seed.clone(), !t.rows.exclude, t.discovering);
        self.library.work_mut(&seed).exclude_splits = enabled;
        self.install(id, book, partial);
        if let Some(t) = self.tab() {
            t.scroll
                .scroll_to_item(t.row_position(t.chapter), ScrollStrategy::Center);
        }
        self.controls.prefetch = None;
        self.controls.next = None;
        self.offline.select = None;
        self.prefetch_chapter(cx);
        self.rebuild_list();
        self.persist(cx);
    }
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| Some(t.id) == self.active)
    }
    pub(super) fn tab_mut(&mut self, id: usize) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    pub fn activate(&mut self, id: usize, cx: &mut Cx) {
        self.picker.open = false;
        self.menu = None;
        self.editions.cancel();
        if self.resume_tab(id, cx) {
            return;
        }
        self.clear_page();
        self.books.editor = None;
        self.active = Some(id);
        self.reader_options();
        self.jump_to_pin(id, cx);
        if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
            self.tab_scroll.scroll_to_item(pos);
        }
        if self.tab().is_some_and(|t| t.reading.is_some()) {
            self.clear_covers();
            self.show_page(cx)
        } else {
            self.refresh_covers(cx)
        }
        self.persist(cx)
    }
    pub fn close(&mut self, id: usize, cx: &mut Cx) {
        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        if self.active == Some(id)
            && self.tabs[pos].reading.is_some()
            && self.pages.contains_key(&self.tabs[pos].page)
        {
            self.record(false, cx);
        }
        self.remember_closed(pos, cx);
        if self.active == Some(id) {
            if let Some(t) = self.tabs.get(pos).or(self.tabs.last()) {
                self.activate(t.id, cx)
            } else {
                self.active = None;
                self.rebuild_list();
                self.clear_page();
                self.refresh_covers(cx)
            }
        }
        self.persist(cx)
    }
    pub fn read(&mut self, idx: usize, manual: Option<usize>, resume: bool, cx: &mut Cx) {
        if manual.is_none()
            && let Some(t) = self.tab()
            && let Some(entry) = t.book.as_ref().and_then(|b| b.chapters.get(idx))
            && !entry.accessible()
            && let Some(version) = entry.editions.first()
        {
            self.menu = Some(view::tabs::Menu::Versions(
                t.id,
                Box::new(version.clone()),
                point(px(120.), px(110.)),
            ));
            cx.notify();
            return;
        }
        // An explicit choice while other sites are still loading wins over auto-start.
        if let Some(id) = self.active
            && let Some(t) = self.tab_mut(id)
            && t.session == Session::TrialPending
        {
            t.session = Session::Trial;
        }
        if manual.is_none() && !resume && self.use_prefetch(idx, cx) {
            return;
        }
        self.load_chapter(idx, manual, resume, false, cx)
    }
    pub fn login(&mut self, site: SourceId, cx: &mut Cx) {
        if self.account_job.is_some() {
            return;
        }
        let Some(source) = self.registry.get(&site) else {
            return;
        };
        let profile = self.profiles.join(site.as_str());
        let url = if site.as_str() == "mangabuff" {
            "https://mangabuff.ru/login"
        } else {
            source.referer()
        };
        self.verified.remove(&site);
        self.account_status = Some(format_ui!(
            "{} · sign in on the website. Close the window if it stays open.",
            "{} · войдите на сайте. Если окно осталось открытым, закройте его.",
            view::source(&site)
        ));
        self.account_job = Some(self.run(
            cx,
            session::open(
                profile,
                url.to_owned(),
                None,
                session::Mode::Interactive,
                self.connection.routes.get(site.as_str()).cloned(),
            ),
            move |s, result, cx| {
                s.account_job = None;
                s.connection.health.remove(&site);
                s.account_status = Some(match result {
                    Err(e) => e,
                    Ok(session::Outcome::Confirmed) => {
                        if site.as_str() == "com-x.life" {
                            sources::network::com_profile_connected();
                        }
                        if !s.library.accounts.contains(&site) {
                            s.library.accounts.push(site.clone());
                            s.persist(cx)
                        }
                        s.verified.insert(site.clone());
                        format_ui!(
                            "{} · signed in",
                            "{} · вход подтверждён",
                            view::source(&site)
                        )
                    }
                    Ok(_) => {
                        format_ui!(
                            "{} · sign-in not confirmed. Check access with “Read in app”.",
                            "{} · вход не подтверждён. Проверьте доступ через «В приложении».",
                            view::source(&site)
                        )
                    }
                });
            },
        ));
        cx.notify()
    }
    pub fn load_chapter(
        &mut self,
        idx: usize,
        manual: Option<usize>,
        resume: bool,
        force: bool,
        cx: &mut Cx,
    ) {
        let Some(id) = self.active else { return };
        if self.tab().is_some_and(|t| t.archive.is_some()) {
            return;
        }
        self.auto = None;
        let profiles = self.profiles.clone();
        let proxies = self.connection.routes.clone();
        let mut accounts = self.library.accounts.clone();
        let reg = self.registry.clone();
        let offset = self
            .tab()
            .filter(|t| !t.session.temporary() && resume && t.chapter == idx)
            .filter(|t| {
                self.library.find(&t.seed.id).is_some_and(|mark| {
                    t.book
                        .as_ref()
                        .and_then(|book| book.chapters.get(idx))
                        .is_some_and(|c| c.volume == mark.volume && c.number == mark.number)
                })
            })
            .and_then(|t| self.library.work(&t.seed.id))
            .map_or(0., |w| w.offset);
        let tab = self.tab_mut(id).unwrap();
        let Some(book) = tab.book.clone() else { return };
        if idx >= book.chapters.len() {
            return;
        }
        let start = if resume && tab.chapter > idx {
            usize::MAX
        } else if resume && tab.chapter == idx {
            tab.page
        } else {
            0
        };
        let pref = tab.preferred.clone();
        tab.rev += 1;
        let rev = tab.rev;
        tab.busy = true;
        tab.error = None;
        tab.denied = None;
        let original = book.clone();
        let job = self.run(
            cx,
            async move {
                let entry = &book.chapters[idx];
                if !force && let Ok(reading) = resolve(&reg, entry, pref.as_ref(), manual).await {
                    return Ok((reading, false));
                }
                for (_, v) in entry.choices() {
                    let site = &v.chapter.manga_id.source;
                    if reg.get(site).is_some()
                        && !accounts.contains(site)
                        && profiles.join(site.as_str()).is_dir()
                    {
                        accounts.push(site.clone());
                    }
                }
                let candidates = entry.profile_order(pref.as_ref(), manual, &accounts);
                let mut missing = None;
                let mut error = tr!("Sign in on the website or choose another translation", "Войдите на сайт или выберите другой перевод").to_owned();
                for &i in &candidates {
                    let version = &entry.editions[i];
                    let site = &version.chapter.manga_id.source;
                    let Some(source) = reg.get(site) else {
                        continue;
                    };
                    let Some(target) = sources::AccountChapter::new(version.clone()) else {
                        continue;
                    };
                    let mode = if manual.is_none() {
                        session::Mode::Check
                    } else {
                        session::Mode::Interactive
                    };
                    match session::open(
                        profiles.join(site.as_str()),
                        target.page.to_string(),
                        Some(target),
                        mode,
                        proxies.get(site.as_str()).cloned(),
                    )
                    .await
                    {
                        Ok(session::Outcome::Pages(pages)) => {
                            if site.as_str() == "com-x.life" {
                                sources::network::com_profile_connected();
                            }
                            return Ok((
                                Reading {
                                    pages,
                                    edition: i,
                                    referer: source.referer(),
                                },
                                true,
                            ));
                        }
                        Ok(session::Outcome::NotFound(status)) => {
                            missing.get_or_insert_with(|| {
                                format_ui!("{} couldn’t open chapter {} ({status}). Check access on the website.", "{} не открыл главу {} ({status}). Проверьте доступ на сайте.",
                                    view::source(site),
                                    entry.number
                                )
                            });
                        }
                        Ok(_) => {
                            error =
                                tr!("No pages received. Check your sign-in and chapter access.", "Сайт не выдал страницы. Проверьте вход и доступ к главе.").into()
                        }
                        Err(e) => error = e,
                    }
                }
                Err(missing.unwrap_or(error))
            },
            move |s, result, cx| {
                let Some(t) = s.tab_mut(id) else { return };
                if t.rev != rev {
                    return;
                }
                t.busy = false;
                if let Ok((mut reading, private)) = result {
                    let version = &original.chapters[idx].editions[reading.edition];
                    let Some((idx, col)) = t.book.as_ref().unwrap().locate(version) else {
                        return;
                    };
                    reading.edition = col;
                    if manual.is_some() {
                        t.preferred = Some(
                            t.book.as_ref().unwrap().chapters[idx].editions[reading.edition]
                                .identity(),
                        )
                    }
                    t.y = offset;
                    t.x = 0.;
                    t.page = if start == usize::MAX {
                        reading.pages.len() - 1
                    } else {
                        start.min(reading.pages.len() - 1)
                    };
                    t.chapter = idx;
                    let continuing = t.reading.is_some();
                    t.reading = Some(reading);
                    t.private = private;
                    if private && !t.session.temporary()
                        && !s
                            .library
                            .accounts
                            .contains(&version.chapter.manga_id.source)
                    {
                        s.library
                            .accounts
                            .push(version.chapter.manga_id.source.clone());
                        s.persist(cx)
                    }
                    if s.active == Some(id) {
                        s.clear_covers();
                        if continuing {
                            s.clear_chapter();
                        } else {
                            s.clear_page();
                        }
                        s.after_open(cx);
                        s.show_page(cx)
                    }
                } else {
                    t.denied = Some((original, idx));
                    t.error = result.err()
                }
            },
        );
        self.tab_mut(id).unwrap().load = Some(job);
        cx.notify()
    }
    pub fn back(&mut self, cx: &mut Cx) {
        self.editions.cancel();
        if let Some(id) = self.active {
            if self.tab().is_some_and(|t| t.archive.is_some()) {
                self.close(id, cx);
                self.switch(Section::Downloads, cx);
                return;
            }
            let t = self.tab_mut(id).unwrap();
            if t.reading.is_some() || t.busy {
                t.rev += 1;
                t.busy = false;
                t.load = None;
                t.error = None;
                t.reading = None;
                (t.chapter, t.page) = t.rows.resume(t.chapter, t.page);
                t.scroll
                    .scroll_to_item(t.row_position(t.chapter), ScrollStrategy::Center);
                t.denied = None;
                self.clear_page();
                self.refresh_covers(cx)
            } else {
                self.active = None;
                self.books.editor = None;
                self.rebuild_list();
                self.refresh_covers(cx)
            }
        }
        cx.notify()
    }
    pub fn record(&mut self, toggle: bool, cx: &mut Cx) {
        if self
            .tab()
            .is_some_and(|t| t.archive.is_some() || t.session.temporary())
        {
            return;
        }
        let Some(t) = self.tab() else { return };
        let Some(entry) = t.book.as_ref().and_then(|b| b.chapters.get(t.chapter)) else {
            return;
        };
        let mut mark = Bookmark {
            id: t.seed.id.clone(),
            title: t.seed.title.clone(),
            cover: t.seed.cover_url.clone(),
            number: entry.number.clone(),
            volume: entry.volume.clone(),
            page: t.page,
            preferred: t.preferred.clone(),
            kind: t.seed.kind.clone(),
            favorite: false,
        };
        let seed = t.seed.clone();
        let book = t.book.clone().unwrap();
        let total = t.reading.as_ref().map(|r| r.pages.len());
        let (chapter, page, y) = (t.chapter, t.page, t.y);
        let tags = t.info.as_ref().map(|info| {
            info.tags
                .iter()
                .map(|t| t.name.clone())
                .chain(info.genres.iter().map(|g| g.name.clone()))
                .collect::<Vec<_>>()
        });
        if self.library.work(&seed.id).is_none_or(|w| !w.checked) {
            self.library.track(&seed, &book);
        }
        if let Some(tags) = tags
            && let Some(w) = self.library.work(&seed.id)
            && w.tags != tags
        {
            self.library.work_mut(&seed).tags = tags
        }
        if !toggle {
            self.library.track_page(&seed, &book, chapter, page, y);
            self.library.work_mut(&seed).last_page_count = total.unwrap_or_default();
            self.reset_recent();
        }
        mark.favorite = self.library.find(&seed.id).is_some_and(|m| m.favorite) ^ toggle;
        self.library.record(mark);
        self.persist(cx);
        self.queue_account_sync(cx);
    }
    pub fn persist(&self, cx: &mut Cx) {
        if let Some(save) = &self.save {
            let mut snapshot = self.library.clone();
            snapshot.collection.tabs = self.capture_tabs();
            let _ = save.send(Some(snapshot));
        }
        cx.notify()
    }
    pub fn turn(&mut self, delta: isize, cx: &mut Cx) {
        let Some(id) = self.active else { return };
        let Some(t) = self.tab() else { return };
        let spread = self.spread(f32::from(t.viewport.bounds().size.width));
        let strip_finished = delta > 0 && self.strip_finished(t);
        self.controls.scroll = 0.;
        self.auto = None;
        let t = self.tab_mut(id).unwrap();
        if t.busy {
            return;
        }
        let Some(reading) = &t.reading else { return };
        let Some(book) = t.book.as_ref() else { return };
        let last = reading.pages.len().saturating_sub(1);
        if spread && ((delta > 0 && t.page + 2 <= last) || (delta < 0 && t.page > 0)) {
            t.page = if delta > 0 {
                t.page + 2
            } else {
                t.page.saturating_sub(2)
            };
            t.y = 0.;
            t.x = 0.;
            self.show_page(cx);
            return;
        }
        match step(
            t.chapter,
            book.chapters.len(),
            if strip_finished || (spread && delta > 0) {
                last
            } else {
                t.page
            },
            reading.pages.len(),
            delta,
        ) {
            Some(Turn::Page(page)) => {
                t.page = page;
                t.y = 0.;
                t.x = 0.;
                self.show_page(cx)
            }
            Some(Turn::Chapter { from_end, .. }) => {
                if let Some(index) = t.adjacent(delta) {
                    self.read(index, None, from_end, cx)
                }
            }
            None => {}
        }
    }
}
