use super::*;
use application::{catalog::Query, library::SavedSearch};

fn summary(q: &SavedSearch) -> String {
    let mut parts = vec![];
    if let Some((_, credit)) = &q.query.credit {
        parts.push(credit.name.clone());
    }
    if !q.query.title.is_empty() {
        parts.push(q.query.title.clone());
    }
    for filter in &q.query.facets {
        parts.push(format!(
            "{}{}",
            if filter.excluded { "−" } else { "#" },
            filter.facet.name
        ));
    }
    for kind in &q.filters.hidden {
        parts.push(format!("−{}", i18n::metadata(kind)));
    }
    if q.hide_dismissed {
        parts.push(tr!("Hide dismissed", "Без неинтересных").into());
    }
    if !q.query.facets.is_empty() {
        parts.push(
            if q.flexible {
                tr!("Flexible", "Гибкий")
            } else {
                tr!("Strict", "Строгий")
            }
            .into(),
        );
    }
    parts.push(
        match q.filters.sort {
            Sort::Popular => tr!("Popularity", "Популярность"),
            Sort::Updated => tr!("Last updated", "Дата обновления"),
            Sort::Newest => tr!("Date added", "Дата добавления"),
            Sort::Rating => tr!("Rating", "Рейтинг"),
        }
        .into(),
    );
    parts.join("  ·  ")
}

impl Shell {
    pub(super) fn toggle_searches(&mut self, w: &mut Window, cx: &mut Cx) {
        self.preview.dismiss();
        self.saved_open = !self.saved_open;
        self.removing_search = None;
        if self.saved_open {
            w.focus(&self.search_name.focus_handle(cx), cx)
        } else {
            w.focus(&self.focus, cx)
        }
        cx.notify();
    }
    fn current_search(&self, name: String) -> SavedSearch {
        let query = Query {
            title: self.query.clone(),
            credit: self.credit.clone(),
            facets: self.picker.applied.clone(),
            ..Default::default()
        };
        SavedSearch::new(
            name,
            query,
            self.library.filters.clone(),
            self.picker.flexible,
            self.library.collection.hide_dismissed,
        )
    }

    pub(super) fn save_search(&mut self, w: &mut Window, cx: &mut Cx) {
        let name = self.search_name.read(cx).value().trim().to_owned();
        if name.chars().count() > 64 {
            return;
        }
        let mut saved = self.current_search(name);
        if saved.name.is_empty() {
            saved.name = summary(&saved).chars().take(64).collect();
        }
        self.library.collection.searches.insert(0, saved);
        self.removing_search = None;
        self.search_name.update(cx, |v, cx| v.set_value("", w, cx));
        self.persist(cx);
    }

    fn open_search(&mut self, index: usize, w: &mut Window, cx: &mut Cx) {
        let Some(q) = self.library.collection.searches.get_mut(index) else {
            return;
        };
        q.unseen = 0;
        let title = q.query.title.clone();
        self.input
            .update(cx, |v, cx| v.set_value(title.clone(), w, cx));
        self.credit = q.query.credit.clone();
        self.picker.applied.clone_from(&q.query.facets);
        self.picker.flexible = q.flexible;
        self.library.filters = q.filters.clone();
        self.library.collection.hide_dismissed = q.hide_dismissed;
        self.landing.similar = None;
        w.focus(&self.focus, cx);
        self.search_current(title, 1, cx);
        self.persist(cx);
    }

    pub(crate) fn check_searches(&mut self, cx: &mut Cx) {
        let ids = self
            .library
            .collection
            .searches
            .iter()
            .filter(|q| q.watch)
            .map(|q| q.id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            self.check_search(id, cx);
        }
    }
    fn check_search(&mut self, id: String, cx: &mut Cx) {
        if self.search_checks.contains_key(&id) {
            return;
        }
        let Some(q) = self
            .library
            .collection
            .searches
            .iter()
            .find(|q| q.id == id && q.watch)
            .cloned()
        else {
            return;
        };
        let registry = self.registry.clone();
        let limit = self.search_limit.clone();
        let key = id.clone();
        let job = self.run(
            cx,
            async move {
                let _slot = limit.acquire().await.ok();
                q.check(&registry).await
            },
            move |s, (rows, sites), cx| {
                s.search_checks.remove(&id);
                if sites.is_empty() && rows.is_empty() {
                    s.search_failures.insert(id);
                    return;
                }
                s.search_failures.remove(&id);
                let added = s.library.observe_search(&id, rows, sites);
                #[cfg(windows)]
                if added > 0
                    && let Some(tray) = &s.tray
                    && let Some(q) = s.library.collection.searches.iter().find(|q| q.id == id)
                {
                    tray.matches(&q.name, added);
                }
                s.persist(cx);
            },
        );
        self.search_checks.insert(key, job);
    }

    pub(super) fn saved_searches(&self, cx: &mut Cx) -> Div {
        let current = summary(&self.current_search(String::new()));
        let mut panel = col()
            .flex_1()
            .gap_2()
            .max_w(px(910.))
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!("Saved searches", "Сохранённые поиски")),
            )
            .child(label(current))
            .child(
                row()
                    .flex_shrink_0()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(&self.search_name)),
                    )
                    .child(
                        btn(
                            "store-search",
                            tr!("Save current", "Сохранить текущий"),
                            true,
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.save_search(w, cx))),
                    ),
            );
        if self.search_name.read(cx).value().chars().count() > 64 {
            panel = panel.child(
                label(tr!("Up to 64 characters", "Не больше 64 символов"))
                    .text_color(rgb(WARNING_FG)),
            );
        }
        panel=panel.child(label(tr!("Open a search for fresh results. Alerts check the first results hourly while the app is running.","Поиск открывает свежую выдачу. Подписки проверяют первые результаты раз в час, пока приложение работает.")));
        let mut list = col()
            .id("searches-list")
            .flex_1()
            .gap_2()
            .overflow_y_scroll();
        for (i, q) in self.library.collection.searches.iter().enumerate() {
            let name = if q.unseen == 0 {
                q.name.clone()
            } else {
                format!("+{}   {}", q.unseen, q.name)
            };
            let mut line = row()
                .flex_shrink_0()
                .rounded_lg()
                .bg(rgb(PANEL))
                .p_2()
                .child(
                    col()
                        .id(("open-search", i))
                        .flex_1()
                        .p_1()
                        .gap_1()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|b| b.bg(rgb(RAISED)))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name),
                        )
                        .child(label(summary(q)))
                        .on_click(cx.listener(move |s, _, w, cx| s.open_search(i, w, cx))),
                );
            if self.removing_search == Some(i) {
                line = line
                    .child(btn(("cancel", i), tr!("Cancel", "Отмена"), false).on_click(
                        cx.listener(|s, _, _, cx| {
                            s.removing_search = None;
                            cx.notify()
                        }),
                    ))
                    .child(
                        btn(("confirm", i), tr!("Delete search", "Удалить поиск"), false)
                            .text_color(rgb(WARNING_FG))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let q = s.library.collection.searches.remove(i);
                                s.search_checks.remove(&q.id);
                                s.search_failures.remove(&q.id);
                                s.removing_search = None;
                                s.persist(cx);
                            })),
                    );
            } else {
                let title = if self.search_checks.contains_key(&q.id) {
                    tr!("Checking…", "Проверяю…")
                } else if q.watch {
                    tr!("✓ Alerts", "✓ Подписка")
                } else {
                    tr!("Subscribe", "Подписаться")
                };
                if self.search_failures.contains(&q.id) {
                    let id = q.id.clone();
                    line = line.child(
                        btn(("retry", i), tr!("Retry", "Повторить"), false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.check_search(id.clone(), cx);
                                cx.notify()
                            },
                        )),
                    );
                }
                line = line
                    .child(btn(("watch", i), title, q.watch).on_click(cx.listener(
                        move |s, _, _, cx| {
                            let saved = &mut s.library.collection.searches[i];
                            saved.toggle();
                            let id = saved.id.clone();
                            if saved.watch {
                                s.check_search(id, cx)
                            } else {
                                s.search_checks.remove(&id);
                                s.search_failures.remove(&id);
                            }
                            s.persist(cx);
                        },
                    )))
                    .child(
                        btn(("remove", i), tr!("Delete", "Удалить"), false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.removing_search = Some(i);
                                cx.notify()
                            },
                        )),
                    );
            }
            list = list.child(line);
        }
        panel.child(list)
    }
}
