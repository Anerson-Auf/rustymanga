use super::*;

pub(super) fn heading(name: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(21.))
        .font_weight(FontWeight::BOLD)
        .truncate()
        .child(name.into())
}
pub(super) fn meta(item: &SearchResult) -> String {
    let kind = item
        .kind
        .as_ref()
        .map(kind_label)
        .map(i18n::metadata)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| source(&item.id.source));
    if let Some(year) = item.year {
        format!("{kind}  {year}")
    } else {
        kind
    }
}
impl Shell {
    pub(super) fn filters(&self, mut content: Div, cx: &mut Cx) -> Div {
        if self.section == Section::Catalog {
            if let Some((site, credit)) = &self.credit {
                let title = format!(
                    "{}   ·   {}   ·   {}",
                    i18n::metadata(credit.role.label()),
                    credit.name,
                    source(site)
                );
                content = content.child(
                    row()
                        .justify_between()
                        .child(label(title).text_color(rgb(TXT)).flex_1())
                        .when(credit.role != domain::manga::Role::Publisher, |r| {
                            let (site, credit) = (site.clone(), credit.clone());
                            let followed = self.library.collection.picks.follows(&site, &credit);
                            r.child(
                                btn(
                                    "follow",
                                    if followed {
                                        tr!("✓ In feed", "✓ В ленте")
                                    } else {
                                        tr!("+ For you", "+ В «Для вас»")
                                    },
                                    followed,
                                )
                                .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        s.library
                                            .collection
                                            .picks
                                            .follow(site.clone(), credit.clone());
                                        s.persist(cx)
                                    },
                                )),
                            )
                        })
                        .child(
                            btn(
                                "clear-credit",
                                tr!("Full catalog  ×", "Весь каталог  ×"),
                                false,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.search(String::new(), 1, cx))),
                        ),
                );
            }
            let mut order = row().id("sort").overflow_x_scroll().flex_shrink_0().gap_1();
            for (i, (sort, text)) in [
                (Sort::Popular, tr!("Popularity", "Популярность")),
                (Sort::Updated, tr!("Last updated", "Дата обновления")),
                (Sort::Rating, tr!("Rating", "Рейтинг")),
                (Sort::Newest, tr!("Date added", "Дата добавления")),
            ]
            .into_iter()
            .enumerate()
            {
                let selected = sort == self.library.filters.sort;
                order = order.child(
                    btn(
                        ("sort", i),
                        if selected {
                            format!("{text} ↓")
                        } else {
                            text.into()
                        },
                        false,
                    )
                    .when(selected, |b| b.bg(rgb(RAISED)).text_color(rgb(0xa7caff)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.library.filters.sort = sort;
                        s.persist(cx);
                        s.search_current(s.query.clone(), 1, cx)
                    })),
                )
            }
            let count: usize = self
                .library
                .collection
                .searches
                .iter()
                .map(|q| q.unseen)
                .sum();
            let text = if count == 0 {
                tr!("Saved searches", "Сохранённые").to_owned()
            } else {
                format_ui!("Saved · +{count}", "Сохранённые · +{count}")
            };
            content = content.child(
                row().flex_shrink_0().child(order.flex_1().min_w_0()).child(
                    btn("saved-searches", text, self.saved_open)
                        .on_click(cx.listener(|s, _, w, cx| s.toggle_searches(w, cx))),
                ),
            );
            if !self.picker.applied.is_empty() {
                content = content.child(self.active_filters(cx));
            }
        }
        content
    }
    pub(super) fn filter_settings(&self, cx: &mut Cx) -> Div {
        let mut kinds = row()
            .flex_wrap()
            .gap_0()
            .flex_shrink_0()
            .child(label(tr!("Hide", "Скрывать")).flex_shrink_0());
        for (i, name) in [
            "Манга",
            "Манхва",
            "Маньхуа",
            "Руманга",
            "Комикс",
            "Новелла",
            "OEL-манга",
        ]
        .into_iter()
        .enumerate()
        {
            let hidden = self.library.filters.hidden.iter().any(|h| h == name);
            let display = i18n::metadata(name);
            kinds = kinds.child(
                btn(
                    ("kind", i),
                    if hidden {
                        format!("× {display}")
                    } else {
                        display.into()
                    },
                    hidden,
                )
                .on_click(cx.listener(move |s, _, _, cx| s.filter(name, cx))),
            );
        }
        let mut sites = row()
            .flex_wrap()
            .flex_shrink_0()
            .gap_0()
            .child(label(tr!("In-app sign-in", "Вход в приложении")).flex_shrink_0());
        for (i, name) in [
            "mangalib",
            "slashlib",
            "remanga",
            "mangabuff",
            "readmanga",
            "com-x.life",
        ]
        .into_iter()
        .enumerate()
        {
            let id = SourceId::new(name);
            if self.registry.get(&id).is_some() {
                let enabled = self.verified.contains(&id);
                sites = sites.child(
                    btn(
                        ("site", i),
                        format!(
                            "{}{}",
                            source(&id),
                            if enabled {
                                tr!(" · signed in", " · вошли")
                            } else {
                                ""
                            }
                        ),
                        false,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.login(id.clone(), cx))),
                )
            }
        }
        col()
            .bg(rgb(PANEL))
            .p_2()
            .gap_1()
            .rounded_xl()
            .flex_shrink_0()
            .child(kinds)
            .child(
                row()
                    .flex_wrap()
                    .child(
                        btn(
                            "blur",
                            tr!("Cover backdrop", "Фон обложки"),
                            self.library.collection.backdrop,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.library.collection.backdrop = !s.library.collection.backdrop;
                            s.persist(cx)
                        })),
                    )
                    .child(
                        btn(
                            "dense",
                            tr!("Compact covers", "Компактные обложки"),
                            self.library.collection.dense,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.library.collection.dense = !s.library.collection.dense;
                            s.persist(cx)
                        })),
                    ),
            )
            .child(sites)
            .when_some(
                std::env::current_exe()
                    .ok()
                    .and_then(|path| Some(path.parent()?.join("browser")))
                    .filter(|dir| dir.join("manifest.json").is_file()),
                |b, dir| {
                    b.child(
                        row()
                            .child(
                                btn(
                                    "browser-extension",
                                    tr!("Chrome and Edge ↗", "Chrome и Edge ↗"),
                                    false,
                                )
                                .tooltip(|w, cx| {
                                    Tooltip::new(tr!(
                                        "Show RustyManga extension folder",
                                        "Показать папку расширения RustyManga"
                                    ))
                                    .build(w, cx)
                                })
                                .on_click(move |_, _, cx| cx.reveal_path(&dir)),
                            )
                            .child(label(tr!(
                                "Load the browser folder as an unpacked extension",
                                "Загрузите папку browser как распакованное расширение"
                            ))),
                    )
                },
            )
            .when_some(self.account_status.clone(), |b, text| b.child(label(text)))
    }
    pub(super) fn cover(&self, item: &SearchResult, width: f32, height: f32) -> Div {
        let mut card = div()
            .relative()
            .w(px(width))
            .h(px(height))
            .flex_shrink_0()
            .rounded(px(13.))
            .bg(rgb(RAISED))
            .overflow_hidden();
        if let Some(t) = self.covers.get(&item.id).and_then(|c| c.poster.as_ref()) {
            card = card.child(
                img(t.image.clone())
                    .rounded(px(13.))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        }
        if let Some(rate) = &item.rating
            && width > 96.
        {
            card = card.child(
                row()
                    .absolute()
                    .bottom_2()
                    .right_2()
                    .bg(rgba(0x090b12cf))
                    .rounded_full()
                    .px_2()
                    .py_1()
                    .text_color(rgb(TXT))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .child(format!("★  {rate}")),
            )
        }
        if let Some(w) = self.library.work(&item.id)
            && w.unread > 0
            && width > 90.
        {
            card = card.child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .bg(rgb(0x2353ad))
                    .text_color(rgb(0xffffff))
                    .text_size(px(12.))
                    .rounded_full()
                    .px_2()
                    .py_1()
                    .child(format!("+{}", w.unread)),
            );
        }
        card
    }
    pub(super) fn poster(
        &self,
        i: usize,
        item: SearchResult,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let pin = if self.section == Section::Picks && self.books.personal.resume() {
            self.library.find(&item.id).cloned()
        } else if self.section == Section::Pins {
            self.mark(i).cloned()
        } else {
            None
        };
        let mark = pin.as_ref().or_else(|| self.library.find(&item.id));
        let skipped = (self.section == Section::Catalog)
            .then(|| self.editions.skipped.get(item.id.source.as_str()))
            .flatten();
        let show_site = self.section == Section::Catalog
            && self.picker.flexible
            && !self.picker.applied.is_empty()
            && self.credit.is_none();
        let note = if self.section == Section::Interests {
            self.interest_reason(&item)
        } else if let Some(terms) = skipped {
            format_ui!("Skipped · {}", "Не учтено · {}", terms.join(", "))
        } else if self.section == Section::Shelf
            && let Some(n) = self.landing.available(&item.id)
        {
            format!(
                "{} · {}",
                quantity(
                    n,
                    [
                        tr!("chapter", "глава"),
                        tr!("chapters", "главы"),
                        tr!("chapters", "глав")
                    ]
                ),
                source(&item.id.source)
            )
        } else if self.section == Section::News {
            self.library
                .work(&item.id)
                .map(|w| {
                    format_ui!(
                        "New · {}   Ch. {}",
                        "Новых · {}   Гл. {}",
                        w.fresh.len(),
                        w.fresh.last().cloned().unwrap_or_default()
                    )
                })
                .unwrap_or_default()
        } else if self.section == Section::Library {
            self.library
                .work(&item.id)
                .map(|w| {
                    if w.waiting() {
                        return format_ui!(
                            "Waiting · {}/{}",
                            "Копится · {}/{}",
                            w.unread,
                            w.wait_for
                        );
                    }
                    format_ui!(
                        "{} · {} unread",
                        "{} · {} в запасе",
                        i18n::metadata(w.status.label()),
                        w.unread
                    )
                })
                .unwrap_or_default()
        } else if matches!(
            self.section,
            Section::History | Section::Pins | Section::Favorites
        ) {
            mark.map(|m| format_ui!("Ch. {} · p. {}", "Гл. {} · стр. {}", m.number, m.page + 1))
                .unwrap_or_default()
        } else if self.section == Section::Catalog && self.editions.ids(&item.id).len() > 1 {
            let count = self.editions.ids(&item.id).len();
            format!(
                "{} · {}",
                meta(&item),
                quantity(
                    count,
                    [
                        tr!("source", "источник"),
                        tr!("sources", "источника"),
                        tr!("sources", "источников")
                    ]
                )
            )
        } else if self.section == Section::Home || show_site {
            meta(&item)
        } else {
            format!("{} · {}", meta(&item), source(&item.id.source))
        };
        let context = item.clone();
        self.preview_card(col().id(("card", i)), &item, cx)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.menu = Some(tabs::Menu::Work(context.clone(), e.position));
                    cx.notify()
                }),
            )
            .w(px(width))
            .gap_1()
            .flex_shrink_0()
            .cursor_pointer()
            .hover(|b| b.text_color(rgb(0x88b8ff)))
            .active(|b| b.opacity(0.8))
            .child(
                self.cover(&item, width, width * 1.43)
                    .when(show_site, |card| {
                        card.child(
                            div()
                                .absolute()
                                .top_2()
                                .right_2()
                                .rounded_full()
                                .px_2()
                                .py_1()
                                .text_size(px(12.))
                                .text_color(rgb(TXT))
                                .bg(rgba(0x090b12e0))
                                .child({
                                    let site = source(&item.id.source);
                                    let other = self.editions.ids(&item.id).len().saturating_sub(1);
                                    if other == 0 {
                                        site
                                    } else {
                                        format!("{site} +{other}")
                                    }
                                }),
                        )
                    }),
            )
            .child(
                label(note)
                    .mt_1()
                    .when(self.section == Section::Interests, |b| {
                        b.text_color(rgb(0x9ec5ff))
                    }),
            )
            .child(
                div()
                    .line_height(px(18.))
                    .h(px(36.))
                    .overflow_hidden()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(item.title.clone()),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                w.focus(&s.focus, cx);
                if let Some(pin) = pin.clone() {
                    s.open_pin(pin, cx)
                } else {
                    s.open(item.clone(), cx)
                }
            }))
    }
    pub(super) fn collection_card(
        &self,
        i: usize,
        shelf: &Shelf,
        item: &SearchResult,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let name = shelf.name.clone();
        col()
            .id(("collection", i))
            .w(px(width))
            .bg(rgb(PANEL))
            .overflow_hidden()
            .flex_shrink_0()
            .rounded_xl()
            .cursor_pointer()
            .hover(|b| b.bg(rgb(RAISED)))
            .child(
                div()
                    .truncate()
                    .p_3()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.clone()),
            )
            .child(self.cover(item, width, width * 0.85))
            .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
            .on_click(cx.listener(move |s, _, _, cx| s.open_shelf(i, true, cx)))
    }
}
