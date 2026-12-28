use super::*;
use application::library::{home::ShelfKind as Block, picks};
use discovery::heading;

#[derive(Default)]
pub(crate) struct Landing {
    pub description: Option<usize>,
    pub similar: Option<editions::Similar>,
    pub catalog_scroll: ScrollHandle,
    pub home_scroll: ScrollHandle,
    selected: Option<domain::MangaId>,
    lengths: HashMap<domain::MangaId, Option<usize>>,
    finished: HashMap<domain::MangaId, Option<bool>>,
    pub range: Option<usize>,
}

fn lengths() -> [(&'static str, &'static str); 3] {
    [
        (
            tr!("One evening", "На вечер"),
            tr!(
                "One evening · 1–30 available chapters",
                "На вечер · 1–30 доступных глав"
            ),
        ),
        (
            tr!("Long reads", "Надолго"),
            tr!(
                "Long reads · 100+ available chapters",
                "Надолго · от 100 доступных глав"
            ),
        ),
        (
            tr!("Completed", "Завершённые"),
            tr!("Completed stories", "Завершённые истории"),
        ),
    ]
}
impl Landing {
    fn measured(&self, i: usize, id: &domain::MangaId) -> bool {
        if i == 2 {
            self.finished.contains_key(id)
        } else {
            self.lengths.contains_key(id)
        }
    }
    pub(super) fn available(&self, id: &domain::MangaId) -> Option<usize> {
        self.range
            .filter(|&i| i < 2)
            .and_then(|_| self.lengths.get(id).copied().flatten())
    }
    fn matches(&self, i: usize, id: &domain::MangaId) -> bool {
        match i {
            0 => matches!(self.lengths.get(id), Some(Some(1..=30))),
            1 => matches!(self.lengths.get(id), Some(Some(100..))),
            _ => self.finished.get(id) == Some(&Some(true)),
        }
    }
}
fn progress_bar(page: usize, total: usize) -> Div {
    div().h(px(4.)).rounded_full().bg(rgba(0xffffff30)).child(
        div()
            .h_full()
            .rounded_full()
            .bg(rgb(0x90b9ff))
            .w(relative((page + 1) as f32 / total as f32)),
    )
}
fn mine() -> [(Section, &'static str); 8] {
    [
        (Section::Library, tr!("All titles", "Библиотека")),
        (Section::Interests, tr!("Interests", "Интересы")),
        (Section::Calendar, tr!("Unlocks", "Разблокировки")),
        (Section::Dismissed, tr!("Not interested", "Не интересно")),
        (Section::History, tr!("History", "История")),
        (Section::Favorites, tr!("Favorites", "Избранное")),
        (Section::Pins, tr!("Bookmarks", "Закладки")),
        (Section::Downloads, tr!("Downloads", "Загрузки")),
    ]
}
pub(crate) fn primary(section: Section) -> Section {
    match section {
        Section::Interests
        | Section::Calendar
        | Section::Dismissed
        | Section::Pins
        | Section::Favorites
        | Section::History
        | Section::Downloads => Section::Library,
        Section::Collections | Section::Shelf | Section::Picks => Section::Home,
        s => s,
    }
}
impl Shell {
    pub(super) fn navigation(&self, width: f32, cx: &mut Cx) -> Div {
        let compact = width < 966.;
        let mut nav = row().gap_1().flex_shrink_0();
        for (i, (section, name)) in [
            (Section::Home, tr!("Home", "Главная")),
            (Section::Catalog, tr!("Catalog", "Каталог")),
            (Section::Library, tr!("Library", "Моё")),
            (Section::News, tr!("New", "Новое")),
        ]
        .into_iter()
        .enumerate()
        {
            let active = primary(self.section) == section;
            nav = nav.child(
                btn(("section", i), name, false)
                    .when(active, |b| {
                        b.bg(rgb(0x243450))
                            .text_color(rgb(0x9ec5ff))
                            .font_weight(FontWeight::BOLD)
                    })
                    .when(compact, |b| b.px_2())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        w.focus(&s.focus, cx);
                        s.switch(section, cx)
                    })),
            );
        }
        let count = self.picker.applied.len();
        let search = row()
            .flex_1()
            .max_w(px(520.))
            .when(compact, |b| b.flex_none().w_full().max_w_full());
        let search = if self.section.mine() {
            search
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Input::new(&self.library_input)),
                )
                .when(!self.books.local_query.is_empty(), |b| {
                    b.child(
                        btn("clear-library-search", tr!("Clear", "Очистить"), false).on_click(
                            cx.listener(|s, _, w, cx| {
                                s.library_input
                                    .update(cx, |field, cx| field.set_value("", w, cx));
                                s.update_library_search(cx);
                                w.focus(&s.library_input.focus_handle(cx), cx)
                            }),
                        ),
                    )
                })
        } else {
            search
                .child(div().min_w_0().flex_1().child(Input::new(&self.input)))
                .child(btn("find", tr!("Search", "Найти"), true).on_click(
                    cx.listener(|s, _, _, cx| {
                        s.search(s.input.read(cx).value().to_string(), 1, cx)
                    }),
                ))
                .child(
                    btn(
                        "filters",
                        if count == 0 {
                            tr!("Filters", "Фильтры").to_owned()
                        } else {
                            format_ui!("Filters · {count}", "Фильтры · {count}")
                        },
                        self.picker.open || count > 0 || !self.library.filters.hidden.is_empty(),
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.open_picker(w, cx))),
                )
        };
        let tools = row()
            .gap_1()
            .flex_shrink_0()
            .when(self.section == Section::Home, |b| {
                b.child(
                    btn(
                        "personalize",
                        tr!("Shelves", "Полки"),
                        matches!(self.menu, Some(tabs::Menu::Home(_))),
                    )
                    .on_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                        w.focus(&s.focus, cx);
                        s.menu = Some(tabs::Menu::Home(e.position()));
                        cx.notify()
                    })),
                )
            })
            .child(
                btn("settings-sites", "⚙", self.section == Section::Sources)
                    .px_2()
                    .aria_label(tr!("Settings and sources", "Настройки и источники"))
                    .tooltip(|w, cx| {
                        Tooltip::new(tr!("Settings and sources", "Настройки и источники"))
                            .build(w, cx)
                    })
                    .on_click(cx.listener(|s, _, w, cx| {
                        w.focus(&s.focus, cx);
                        s.switch(Section::Sources, cx)
                    })),
            )
            .child(
                btn(
                    "quick",
                    "☰",
                    matches!(self.menu, Some(tabs::Menu::Commands)),
                )
                .px_2()
                .aria_label(tr!("Quick access", "Быстрый переход"))
                .tooltip(|w, cx| {
                    Tooltip::new(tr!("Quick access · Ctrl+K", "Быстрый переход · Ctrl K"))
                        .build(w, cx)
                })
                .on_click(cx.listener(|s, _, w, cx| {
                    w.focus(&s.focus, cx);
                    s.menu = Some(tabs::Menu::Commands);
                    cx.notify()
                })),
            );
        let mut top = col().flex_shrink_0().gap_2();
        top = if compact {
            top.child(row().justify_between().child(nav).child(tools))
                .child(search)
        } else {
            top.child(
                row()
                    .justify_between()
                    .child(nav)
                    .child(search)
                    .child(tools),
            )
        };
        if primary(self.section) == Section::Library {
            let mut list = row().id("mine").flex_wrap().gap_1();
            for (i, (sec, name)) in mine().into_iter().enumerate() {
                list = list.child(
                    btn(("mine", i), name, false)
                        .px_2()
                        .when(self.section == sec, |b| {
                            b.bg(rgb(RAISED))
                                .text_color(rgb(0x9ec5ff))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .on_click(cx.listener(move |s, _, _, cx| s.switch(sec, cx))),
                );
            }
            top = top.child(list);
        } else if self.section == Section::Sources {
            top = top.child(
                row()
                    .child(
                        btn(
                            "snow",
                            if self.library.snow {
                                tr!("❄  Snow on", "❄  Снег включён")
                            } else {
                                tr!("❄  Holiday mode", "❄  Новогодний режим")
                            },
                            self.library.snow,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.library.snow = !s.library.snow;
                            s.persist(cx)
                        })),
                    )
                    .child(
                        btn(
                            "prefs",
                            tr!("Sign-in and appearance", "Входы и оформление"),
                            false,
                        )
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, w, cx| s.open_preferences(w, cx))),
                    ),
            );
        }
        top
    }

    pub(super) fn home_settings(&self, mut panel: Stateful<Div>, cx: &mut Cx) -> Stateful<Div> {
        let layout = &self.library.collection.home;
        panel = panel.child(
            row()
                .justify_between()
                .mx_2()
                .child(heading(tr!("My shelves", "Мои полки")))
                .child(
                    btn("done-home", tr!("Done", "Готово"), false)
                        .text_color(rgb(0x9ec5ff))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.menu = None;
                            cx.notify()
                        })),
                ),
        );
        let order = layout.order();
        for (i, &kind) in order.iter().enumerate() {
            let on = layout.visible(kind);
            let mut line = row().gap_1().flex_shrink_0().child(
                btn(
                    ("show-home", i),
                    format!(
                        "{}  {}",
                        if on { "✓" } else { "○" },
                        i18n::metadata(kind.label())
                    ),
                    false,
                )
                .px_1()
                .flex_1()
                .justify_start()
                .when(!on, |b| b.text_color(rgb(MUTED)))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.library.collection.home.toggle(kind);
                    s.refresh_covers(cx);
                    s.persist(cx)
                })),
            );
            for (step, cap, hint) in [
                (-1isize, "↑", tr!("Move shelf up", "Поднять полку")),
                (1, "↓", tr!("Move shelf down", "Опустить полку")),
            ] {
                if i.checked_add_signed(step).is_some_and(|j| j < order.len()) {
                    line = line.child(
                        btn(("shift-home", i * 2 + usize::from(step > 0)), cap, false)
                            .px_2()
                            .aria_label(hint)
                            .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.library.collection.home.shift(kind, step);
                                s.persist(cx)
                            })),
                    );
                }
            }
            panel = panel.child(line);
        }
        panel
            .child(
                btn(
                    "home-density",
                    tr!("Compact covers", "Компактные обложки"),
                    self.library.collection.dense,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.library.collection.dense = !s.library.collection.dense;
                    s.persist(cx)
                })),
            )
            .child(
                btn(
                    "home-reset",
                    tr!("Restore defaults", "Вернуть исходный вид"),
                    false,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.library.collection.home = Default::default();
                    s.library.collection.dense = false;
                    s.refresh_covers(cx);
                    s.persist(cx)
                })),
            )
    }

    pub fn reset_recent(&mut self) {
        self.landing.selected = None;
    }
    fn recent(&self) -> Vec<&Bookmark> {
        let mut marks = self.library.recent_reading().take(3).collect::<Vec<_>>();
        if let Some(i) = marks
            .iter()
            .position(|m| Some(&m.id) == self.landing.selected.as_ref())
        {
            marks.swap(0, i)
        }
        marks
    }
    pub fn hero_id(&self) -> Option<domain::MangaId> {
        if !self.library.collection.home.visible(Block::Continue) {
            return None;
        }
        self.recent().first().map(|m| m.id.clone())
    }
    pub fn home_covers(&self) -> Vec<SearchResult> {
        let layout = &self.library.collection.home;
        let mut items = Vec::new();
        if layout.visible(Block::Continue) {
            items.extend(self.recent().into_iter().map(Bookmark::item))
        }
        if layout.visible(Block::Updates) {
            items.extend(
                self.library
                    .picks_for(picks::Block::New, &[])
                    .into_iter()
                    .take(12),
            )
        }
        for shelf in &self.shelves {
            let latest = shelf.id == 26;
            if layout.visible(if latest { Block::Latest } else { Block::Charts }) {
                items.extend(
                    shelf
                        .titles
                        .iter()
                        .filter(|t| self.allowed(t))
                        .take(if latest { 12 } else { 5 })
                        .cloned(),
                )
            }
        }
        if layout.visible(Block::Collections) {
            items.extend(
                self.visible_collections()
                    .take(8)
                    .map(|(_, _, t)| t.clone()),
            )
        }
        items
    }

    fn page_total(&self, m: &Bookmark) -> Option<usize> {
        self.library
            .work(&m.id)
            .map(|w| w.last_page_count)
            .filter(|n| *n > m.page)
    }
    fn recent_panel(&self, width: f32, cx: &mut Cx) -> Option<Div> {
        let recent = self.recent();
        let mark = *recent.first()?;
        let seed = mark.item();
        let pin = mark.clone();
        let slim = width < 820.;
        let cover_width = if slim { 100. } else { 124. };
        let art = self
            .preview_card(
                self.cover(&seed, cover_width, cover_width * 1.43)
                    .id("resume-cover"),
                &seed,
                cx,
            )
            .aria_label(tr!("About", "О произведении"))
            .cursor_pointer()
            .hover(|b| b.opacity(0.85))
            .on_click(cx.listener(move |s, _, _, cx| s.show_details(seed.clone(), cx)));
        let total = self.page_total(mark);
        let mut body = col()
            .flex_1()
            .max_w(px(560.))
            .gap_2()
            .child(
                div()
                    .text_size(px(if slim { 21. } else { 25. }))
                    .line_height(px(29.))
                    .max_h(px(58.))
                    .overflow_hidden()
                    .font_weight(FontWeight::BOLD)
                    .child(mark.title.clone()),
            )
            .child(
                label(format_ui!(
                    "Chapter {}   ·   Page {}{}",
                    "Глава {}   ·   Стр. {}{}",
                    mark.number,
                    mark.page + 1,
                    total
                        .map(|n| format_ui!(" of {n}", " из {n}"))
                        .unwrap_or_default()
                ))
                .text_color(rgb(0xd6e0f3)),
            );
        if let Some(n) = total {
            body = body.child(progress_bar(mark.page, n));
        }
        body = body.child(
            row().mt_1().child(
                btn("resume-main", tr!("▶   Continue", "▶   Продолжить"), true)
                    .h(px(38.))
                    .px_4()
                    .bg(rgb(0x94bcff))
                    .text_color(rgb(0x0d1b32))
                    .on_click(cx.listener(move |s, _, _, cx| s.open_pin(pin.clone(), cx))),
            ),
        );
        let hero = row()
            .flex_1()
            .gap_4()
            .p_4()
            .rounded_2xl()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x1b202b))
            .when_some(self.backdrop.as_ref(), |b, (pic, _)| {
                b.child(
                    img(pic.image.clone())
                        .absolute()
                        .size_full()
                        .inset_0()
                        .object_fit(ObjectFit::Cover)
                        .rounded_2xl()
                        .opacity(0.42),
                )
                .child(div().absolute().inset_0().rounded_2xl().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(0x191d2700), 0.),
                    linear_color_stop(rgb(0x191d27), 0.72),
                )))
            })
            .child(art)
            .child(body);
        let mut books = if slim {
            col().gap_2()
        } else {
            row().items_stretch().gap_3()
        };
        books = books.child(hero.when(slim, |b| b.flex_none().w_full()));
        if recent.len() > 1 {
            let mut others = if slim {
                row()
            } else {
                col().gap_2().justify_center().w(relative(0.36))
            };
            for (i, m) in recent.into_iter().enumerate().skip(1) {
                let item = m.item();
                let id = item.id.clone();
                let thumb = if slim { 39. } else { 54. };
                others = others.child(
                    self.preview_card(row().id(("recent", i)), &item, cx)
                        .p_2()
                        .gap_3()
                        .rounded_xl()
                        .when(slim, |b| b.flex_1())
                        .when(!slim, |b| b.h(px(100.)))
                        .bg(rgb(PANEL))
                        .hover(|b| b.bg(rgb(RAISED)))
                        .cursor_pointer()
                        .child(self.cover(&item, thumb, thumb * 1.43))
                        .child(
                            col()
                                .flex_1()
                                .gap_1()
                                .child(
                                    label(item.title)
                                        .text_color(rgb(TXT))
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(label(format_ui!(
                                    "Ch. {}   ·   Page {}",
                                    "Гл. {}   ·   Стр. {}",
                                    m.number,
                                    m.page + 1
                                )))
                                .when_some(self.page_total(m), |b, n| {
                                    b.child(progress_bar(m.page, n))
                                }),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.landing.selected = Some(id.clone());
                            s.refresh_covers(cx);
                            cx.notify()
                        })),
                );
            }
            books = books.child(others);
        }
        Some(
            col()
                .gap_2()
                .flex_shrink_0()
                .child(
                    row()
                        .justify_between()
                        .child(heading(tr!("Continue reading", "Продолжить")))
                        .child(
                            btn("recent-all", tr!("History  →", "История  →"), false)
                                .text_color(rgb(0x9ec5ff))
                                .on_click(
                                    cx.listener(|s, _, _, cx| s.switch(Section::History, cx)),
                                ),
                        ),
                )
                .child(books),
        )
    }
    pub fn show_details(&mut self, seed: SearchResult, cx: &mut Cx) {
        self.open(seed, cx);
        if self.tab().is_some_and(|t| t.reading.is_some()) {
            self.back(cx)
        }
        if let Some(t) = self.active.and_then(|id| self.tab_mut(id)) {
            t.jump = None
        }
    }

    fn charts(&self, width: f32, cx: &mut Cx) -> Div {
        let compact = width < 850.;
        let mut groups = if compact {
            col().gap_3()
        } else {
            row().items_start().gap_3()
        };
        for (i, s) in self.shelves.iter().enumerate().filter(|(_, s)| s.id != 26) {
            let mut group =
                col()
                    .gap_2()
                    .when(!compact, |b| b.flex_1())
                    .when(compact, |b| b.flex_shrink_0())
                    .child(
                        row()
                            .justify_between()
                            .child(heading(i18n::shelf_name(&s.name).to_owned()))
                            .child(btn(("more", i), tr!("All →", "Все →"), false).on_click(
                                cx.listener(move |s, _, _, cx| s.open_shelf(i, false, cx)),
                            )),
                    );
            for (j, item) in s
                .titles
                .iter()
                .filter(|t| self.allowed(t))
                .take(5)
                .enumerate()
            {
                let seed = item.clone();
                let title = item.title.clone();
                group = group.child(
                    self.preview_card(row().id(("pick", i * 10 + j)), item, cx)
                        .flex_shrink_0()
                        .bg(rgb(PANEL))
                        .p_2()
                        .gap_3()
                        .rounded_xl()
                        .hover(|b| b.bg(rgb(RAISED)))
                        .cursor_pointer()
                        .child(self.cover(item, 58., 83.))
                        .child(
                            col()
                                .flex_1()
                                .gap_1()
                                .child(label(discovery::meta(item)))
                                .child(
                                    div()
                                        .max_h(px(38.))
                                        .overflow_hidden()
                                        .line_height(px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title.clone()),
                                )
                                .when_some(item.rating.clone(), |b, r| {
                                    b.child(label(format!("★  {r}")).text_color(rgb(0xffda86)))
                                }),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            w.focus(&s.focus, cx);
                            s.open(seed.clone(), cx)
                        })),
                );
            }
            if s.titles.iter().any(|t| self.allowed(t)) {
                groups = groups.child(group)
            }
        }

        groups.flex_shrink_0()
    }
    fn candidates(&self) -> Vec<SearchResult> {
        let mut seen = std::collections::HashSet::new();
        self.shelves
            .iter()
            .flat_map(|s| &s.titles)
            .chain(
                self.library
                    .collection
                    .works
                    .iter()
                    .filter(|w| !w.rating_only())
                    .map(|w| &w.item),
            )
            .filter(|t| self.allowed(t) && seen.insert(t.id.clone()))
            .cloned()
            .collect()
    }
    pub(super) fn more_lengths(&self, i: usize) -> bool {
        self.candidates()
            .iter()
            .any(|t| !self.landing.measured(i, &t.id))
    }
    fn matches_length(&self, i: usize) -> Shelf {
        let titles = self
            .candidates()
            .into_iter()
            .filter(|t| {
                if i == 2 && self.library.work(&t.id).is_some_and(|w| w.completed) {
                    return true;
                }
                self.landing.matches(i, &t.id)
            })
            .collect();
        Shelf {
            id: 0,
            name: lengths()[i].1.to_string(),
            titles,
        }
    }
    pub(super) fn by_length(&mut self, i: usize, more: bool, cx: &mut Cx) {
        self.landing.range = Some(i);
        self.shelf_job = None;
        self.shelf = Some(self.matches_length(i));
        self.switch(Section::Shelf, cx);
        if !more && self.count() > 0 {
            return;
        }
        let batch = self
            .candidates()
            .into_iter()
            .filter(|t| !self.landing.measured(i, &t.id))
            .take(8)
            .collect::<Vec<_>>();
        if batch.is_empty() {
            return;
        }
        let registry = self.registry.clone();
        self.shelf_job = Some(self.run(
            cx,
            async move {
                let check = |item: &SearchResult| {
                    let id = item.id.clone();
                    let source = registry.get(&id.source);
                    async move {
                        let res = tokio::time::timeout(std::time::Duration::from_secs(10), async {
                            let source = source?;
                            if i == 2 {
                                return Some(usize::from(
                                    source.get_info(&id.external_id).await.ok()?.completed,
                                ));
                            }
                            let ch = source.get_chapters(&id.external_id).await.ok()?;
                            Some(merge(ch).iter().filter(|row| row.accessible()).count())
                        })
                        .await
                        .ok()
                        .flatten();
                        (id, res)
                    }
                };
                let mut found = Vec::new();
                for pair in batch.chunks(2) {
                    if let [a, b] = pair {
                        let (a, b) = tokio::join!(check(a), check(b));
                        found.extend([a, b]);
                    } else {
                        found.push(check(&pair[0]).await)
                    }
                }
                found
            },
            move |s, found, cx| {
                s.shelf_job = None;
                if i == 2 {
                    s.landing
                        .finished
                        .extend(found.into_iter().map(|(id, n)| (id, n.map(|v| v > 0))))
                } else {
                    s.landing.lengths.extend(found)
                }
                s.shelf = Some(s.matches_length(i));
                if s.section == Section::Shelf && s.active.is_none() {
                    s.refresh_covers(cx)
                }
            },
        ))
    }
    fn explore(&self, cx: &mut Cx) -> Div {
        let mut line = row().flex_wrap().gap_2();
        for (i, (name, genre)) in [
            (tr!("Light reads", "Лёгкое чтение"), "Комедия"),
            (tr!("Dark fantasy", "Мрачное фэнтези"), "Тёмное фэнтези"),
            (tr!("Romance", "Романтика"), "Романтика"),
            (tr!("Adventure", "Приключения"), "Приключения"),
        ]
        .into_iter()
        .enumerate()
        {
            line = line.child(
                btn(("mood", i), name, false)
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let names = if i == 1 {
                            vec!["Фэнтези", "Ужасы"]
                        } else {
                            vec![genre]
                        };
                        s.find_facets(
                            names
                                .into_iter()
                                .map(|name| Facet {
                                    kind: FacetKind::Genre,
                                    name: name.to_string(),
                                })
                                .collect(),
                            w,
                            cx,
                        )
                    })),
            );
        }
        for (i, (name, title)) in lengths().into_iter().enumerate() {
            line = line.child(
                btn(("length", i), name, false)
                    .bg(rgb(RAISED))
                    .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                    .on_click(cx.listener(move |s, _, _, cx| s.by_length(i, false, cx))),
            );
        }
        col()
            .gap_2()
            .flex_shrink_0()
            .child(
                row()
                    .justify_between()
                    .child(heading(tr!("What to read", "Что почитать")))
                    .child(
                        btn("picks", tr!("For you  →", "Для вас  →"), false)
                            .on_click(cx.listener(|s, _, _, cx| s.switch(Section::Picks, cx))),
                    ),
            )
            .child(line)
    }
    pub(super) fn find_facets(&mut self, facets: Vec<Facet>, w: &mut Window, cx: &mut Cx) {
        self.input
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.picker.applied = facets
            .into_iter()
            .map(|facet| FacetFilter {
                facet,
                excluded: false,
            })
            .collect();
        self.search(String::new(), 1, cx);
        w.focus(&self.focus, cx);
    }
    pub(super) fn homepage(&self, width: f32, cx: &mut Cx) -> Stateful<Div> {
        let mut home = col()
            .id("home-scroll")
            .track_scroll(&self.landing.home_scroll)
            .flex_1()
            .overflow_y_scroll()
            .gap_5()
            .pb_4();
        let pitch = if self.library.collection.dense {
            125.
        } else {
            156.
        };
        let cols = ((width - 30.) / pitch).floor().clamp(3., 12.) as usize;
        let size = ((width - 44. - (cols - 1) as f32 * 12.) / cols as f32).floor();
        let layout = &self.library.collection.home;
        let mut shown = false;
        for kind in layout.order().into_iter().filter(|k| layout.visible(*k)) {
            let block =
                match kind {
                    Block::Continue => {
                        let Some(panel) = self.recent_panel(width, cx) else {
                            continue;
                        };
                        panel
                    }
                    Block::Latest | Block::Updates => {
                        let updates = kind == Block::Updates;
                        let latest = self.shelves.iter().enumerate().find(|(_, s)| s.id == 26);
                        let mut strip = row().gap_3().flex_shrink_0();
                        let mut title = i18n::metadata(kind.label()).to_string();
                        let mut index = None;
                        let items = if updates {
                            self.library.picks_for(picks::Block::New, &[])
                        } else if let Some((i, s)) = latest {
                            title = i18n::shelf_name(&s.name).to_owned();
                            index = Some(i);
                            s.titles
                                .iter()
                                .filter(|t| self.allowed(t))
                                .take(cols)
                                .cloned()
                                .collect()
                        } else {
                            vec![]
                        };
                        let loading = !updates && self.loading && self.shelves.is_empty();
                        if items.is_empty() && !loading {
                            continue;
                        }
                        if loading {
                            for _ in 0..cols {
                                strip = strip.child(
                                    div()
                                        .flex_shrink_0()
                                        .rounded_xl()
                                        .bg(rgb(PANEL))
                                        .w(px(size))
                                        .h(px(size * 1.43)),
                                )
                            }
                        }
                        for (j, item) in items.into_iter().take(cols).enumerate() {
                            strip = strip.child(self.poster(
                                j + if updates { 100 } else { 0 },
                                item,
                                size,
                                cx,
                            ))
                        }
                        col()
                            .gap_2()
                            .flex_shrink_0()
                            .child(row().justify_between().child(heading(title)).when(
                                !loading,
                                |b| {
                                    b.child(
                                        btn(
                                            ("all-home", usize::from(updates)),
                                            tr!("All  →", "Все  →"),
                                            false,
                                        )
                                        .text_color(rgb(0x9ec5ff))
                                        .on_click(
                                            cx.listener(move |s, _, _, cx| {
                                                if let Some(i) = index {
                                                    s.open_shelf(i, false, cx)
                                                } else {
                                                    s.switch(Section::News, cx)
                                                }
                                            }),
                                        ),
                                    )
                                },
                            ))
                            .child(strip)
                    }
                    Block::Charts => {
                        if !self
                            .shelves
                            .iter()
                            .any(|s| s.id != 26 && s.titles.iter().any(|i| self.allowed(i)))
                        {
                            continue;
                        }
                        self.charts(width, cx)
                    }
                    Block::Explore => self.explore(cx),
                    Block::Collections => {
                        if self.visible_collections().next().is_none() {
                            continue;
                        }
                        let mut cards = row()
                            .id("collections")
                            .overflow_x_scroll()
                            .flex_shrink_0()
                            .gap_3();
                        for (i, shelf, cover) in self.visible_collections().take(8) {
                            cards = cards.child(self.collection_card(i, shelf, cover, 194., cx))
                        }
                        col()
                            .gap_2()
                            .flex_shrink_0()
                            .child(
                                row()
                                    .justify_between()
                                    .child(heading(tr!("Collections", "Коллекции")))
                                    .child(
                                        btn("all-collections", tr!("All  →", "Все  →"), false)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.switch(Section::Collections, cx)
                                            })),
                                    ),
                            )
                            .child(cards)
                    }
                };
            shown = true;
            home = home.child(block);
        }
        if !shown {
            home = home.child(label(tr!(
                "Nothing here yet. Choose shelves or find a book in the catalog.",
                "Здесь пока пусто. Выберите полки или найдите книгу в каталоге."
            )))
        }
        home.child(
            row().flex_shrink_0().justify_center().child(
                btn(
                    "refresh",
                    tr!("Refresh shelves", "Обновить подборки"),
                    false,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.landing.lengths.clear();
                    s.landing.finished.clear();
                    s.shelves.clear();
                    s.home(1, cx);
                    cx.notify()
                })),
            ),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Landing, SourceId};
    #[test]
    fn lengths_exclude_missing_or_locked_only_titles() {
        let mut l = Landing::default();
        let id = domain::MangaId {
            source: SourceId::new("remanga"),
            external_id: "test".into(),
        };
        for (n, short, long) in [
            (None, false, false),
            (Some(0), false, false),
            (Some(1), true, false),
            (Some(30), true, false),
            (Some(31), false, false),
            (Some(99), false, false),
            (Some(100), false, true),
        ] {
            l.lengths.insert(id.clone(), n);
            assert_eq!((l.matches(0, &id), l.matches(1, &id)), (short, long));
            assert!(!l.matches(2, &id))
        }
        l.finished.insert(id.clone(), Some(true));
        assert!(l.matches(2, &id))
    }
}
