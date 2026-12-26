use super::*;

fn heading(name: impl Into<SharedString>) -> Div {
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
        let input = self.input.read(cx).value().to_string();
        if self.suggest
            && let Some((start, word)) = input.rsplit_once('#')
        {
            let mut tags = row().id("tags").overflow_x_scroll().flex_shrink_0().gap_1();
            let names = suggestions(&input, &self.tags);
            if names.is_empty() {
                tags = tags.child(label(if self.tags.is_empty() {
                    "Подсказки пока недоступны"
                } else {
                    "Такого тега нет. Попробуйте другое название."
                }))
            }
            for (i, name) in names.into_iter().enumerate() {
                let tag = format!("#{}{name}", if word.starts_with('-') { "-" } else { "" });
                let value = format!("{start}{tag} ");
                tags = tags.child(btn(("tag", i), tag, false).bg(rgb(RAISED)).on_click(
                    cx.listener(move |s, _, w, cx| {
                        s.input
                            .update(cx, |f, cx| f.set_value(value.clone(), w, cx));
                        s.search(value.clone(), 1, cx);
                        s.suggest = false;
                        w.focus(&s.focus, cx)
                    }),
                ));
            }
            content = content.child(tags);
        }
        if self.section == Section::Catalog {
            if let Some((site, credit)) = &self.credit {
                let title = format!(
                    "{}   ·   {}   ·   {}",
                    credit.role.label(),
                    credit.name,
                    source(site)
                );
                content =
                    content.child(
                        row()
                            .justify_between()
                            .child(label(title).text_color(rgb(TXT)))
                            .child(btn("clear-credit", "Весь каталог  ×", false).on_click(
                                cx.listener(|s, _, _, cx| s.search(String::new(), 1, cx)),
                            )),
                    );
            }
            let mut order = row().id("sort").overflow_x_scroll().flex_shrink_0().gap_1();
            for (i, (sort, text)) in [
                (Sort::Popular, "Популярность"),
                (Sort::Updated, "Дата обновления"),
                (Sort::Rating, "Рейтинг"),
                (Sort::Newest, "Дата добавления"),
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
            content = content.child(order)
        }
        if self.panels {
            let mut kinds = row()
                .flex_wrap()
                .gap_0()
                .flex_shrink_0()
                .child(label("Скрывать").flex_shrink_0());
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
                kinds = kinds.child(
                    btn(
                        ("kind", i),
                        if hidden {
                            format!("× {name}")
                        } else {
                            name.into()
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
                .child(label("Вход в приложении").flex_shrink_0());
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
                            format!("{}{}", source(&id), if enabled { " · вошли" } else { "" }),
                            false,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| s.login(id.clone(), cx))),
                    )
                }
            }
            content = content.child(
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
                            .when(cfg!(windows), |r| {
                                r.child(
                                    btn("tray", "Закрывать в трей", self.library.collection.tray)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            #[cfg(windows)]
                                            {
                                                let next = !s.library.collection.tray;
                                                if s.tray.as_ref().is_some_and(|t| t.enable(next)) {
                                                    s.library.collection.tray = next;
                                                    s.persist(cx)
                                                } else {
                                                    s.account_status = Some(
                                                        "Не удалось создать значок в трее".into(),
                                                    );
                                                    cx.notify()
                                                }
                                            }
                                        })),
                                )
                            })
                            .child(
                                btn("blur", "Фон обложки", self.library.collection.backdrop)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.library.collection.backdrop =
                                            !s.library.collection.backdrop;
                                        s.persist(cx)
                                    })),
                            )
                            .child(
                                btn("dense", "Компактные обложки", self.library.collection.dense)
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
                                        btn("browser-extension", "Chrome и Edge ↗", false)
                                            .tooltip(|w, cx| {
                                                Tooltip::new("Показать папку расширения RustyManga")
                                                    .build(w, cx)
                                            })
                                            .on_click(move |_, _, cx| cx.reveal_path(&dir)),
                                    )
                                    .child(label(
                                        "Загрузите папку browser как распакованное расширение",
                                    )),
                            )
                        },
                    )
                    .when(matches!(self.update, Update::Idle), |b| {
                        b.child(
                            row()
                                .child(label(format!("RustyManga {}", updates::CURRENT)))
                                .child(
                                    btn("updates", "Проверить обновления", false).on_click(
                                        cx.listener(|s, _, _, cx| s.check_update(true, cx)),
                                    ),
                                ),
                        )
                    })
                    .when_some(self.account_status.clone(), |b, text| b.child(label(text))),
            );
        }
        content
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
        if let Some(t) = self.covers.get(&item.id) {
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
        let pin = if self.section == Section::Pins {
            self.mark(i).cloned()
        } else {
            None
        };
        let mark = pin.as_ref().or_else(|| self.library.find(&item.id));
        let note = if self.section == Section::News {
            self.library
                .work(&item.id)
                .map(|w| {
                    format!(
                        "Новых · {}   Гл. {}",
                        w.fresh.len(),
                        w.fresh.last().cloned().unwrap_or_default()
                    )
                })
                .unwrap_or_default()
        } else if self.section == Section::Library {
            self.library
                .work(&item.id)
                .map(|w| format!("{} · {} в запасе", w.status.label(), w.unread))
                .unwrap_or_default()
        } else if matches!(
            self.section,
            Section::History | Section::Pins | Section::Favorites
        ) {
            mark.map(|m| format!("Гл. {} · стр. {}", m.number, m.page + 1))
                .unwrap_or_default()
        } else if self.section == Section::Home {
            meta(&item)
        } else {
            format!("{} · {}", meta(&item), source(&item.id.source))
        };
        let tip = item.title.clone();
        let context = item.clone();
        col()
            .id(("card", i))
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
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .child(self.cover(&item, width, width * 1.43))
            .child(label(note).mt_1())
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
    pub(super) fn homepage(&self, width: f32, cx: &mut Cx) -> Stateful<Div> {
        let mut home = col()
            .id("home-scroll")
            .flex_1()
            .overflow_y_scroll()
            .gap_4()
            .pb_4();
        let cols = ((width - 30.) / 156.).floor().clamp(3., 10.);
        let size = ((width - 44. - (cols - 1.) * 12.) / cols).floor();
        if self.loading && self.shelves.is_empty() {
            let mut pending = row().gap_3();
            for _ in 0..cols as usize {
                pending = pending.child(
                    div()
                        .rounded_xl()
                        .bg(rgb(PANEL))
                        .w(px(size))
                        .h(px(size * 1.43)),
                )
            }
            return home.child(heading("Обзор")).child(pending);
        }
        if let Some((i, s)) = self.shelves.iter().enumerate().find(|(_, s)| s.id == 26) {
            let mut strip = row().id("new").overflow_x_scroll().gap_3().flex_shrink_0();
            for (j, item) in s
                .titles
                .iter()
                .filter(|t| self.allowed(t))
                .take(cols as usize)
                .enumerate()
            {
                strip = strip.child(self.poster(j, item.clone(), size, cx))
            }
            home = home
                .child(
                    row()
                        .justify_between()
                        .child(heading(s.name.clone()))
                        .child(
                            btn("all-new", "Все →", false).on_click(
                                cx.listener(move |s, _, _, cx| s.open_shelf(i, false, cx)),
                            ),
                        ),
                )
                .child(strip)
        }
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
                            .child(heading(s.name.clone()))
                            .child(btn(("more", i), "Все →", false).on_click(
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
                    row()
                        .id(("pick", i * 10 + j))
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
                                .child(label(meta(item)))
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
                        .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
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
        home = home.child(groups.flex_shrink_0());
        if self.visible_collections().next().is_some() {
            let mut cards = row()
                .id("collections")
                .overflow_x_scroll()
                .flex_shrink_0()
                .gap_3();
            for (i, shelf, cover) in self.visible_collections().take(8) {
                cards = cards.child(self.collection_card(i, shelf, cover, 194., cx))
            }
            home = home
                .child(
                    row().justify_between().child(heading("Коллекции")).child(
                        btn("all-collections", "Все →", false).on_click(
                            cx.listener(|s, _, _, cx| s.switch(Section::Collections, cx)),
                        ),
                    ),
                )
                .child(cards);
        }
        home.child(
            row()
                .justify_center()
                .child(
                    btn("refresh", "Обновить обзор", false).on_click(cx.listener(|s, _, _, cx| {
                        s.shelves.clear();
                        s.home(1, cx);
                        cx.notify()
                    })),
                ),
        )
    }
}
