use super::*;
use application::library::{Status, now};

#[derive(Default)]
pub(crate) struct Shelves {
    pub interests: super::interests::State,
    pub local_query: String,
    pub filter: Option<Status>,
    pub sort: usize,
    pub folder: Option<String>,
    pub rows: Vec<SearchResult>,
    pub category: usize,
    pub personal: super::personal::Feed,
    pub reason: String,
    pub candidates: Vec<SearchResult>,
    pub pick_job: Option<Job>,
    pub editor: Option<usize>,
    pub calendar: bool,
    pub openings: Vec<application::library::Opening>,
    pub reminder: Option<(usize, usize)>,
}

impl Shelves {
    pub fn matches(&self, title: &str) -> bool {
        self.local_query.is_empty() || normalized(title).contains(&self.local_query)
    }
}
impl Shell {
    pub fn update_library_search(&mut self, cx: &mut Cx) {
        let query = normalized(&self.library_input.read(cx).value());
        if self.books.local_query != query {
            self.books.local_query = query;
            self.offline.start = 0;
            self.refresh_list(cx);
        }
    }

    pub fn request_picks(&mut self, cx: &mut Cx) {
        self.books.candidates.clear();
        self.books.pick_job = None;
        if self.books.personal.enabled {
            self.request_feed(cx);
            return;
        }
        if self.books.category > 2 {
            return;
        }
        let Some(tag) = self
            .library
            .pick_tag(self.books.category)
            .map(str::to_string)
        else {
            return;
        };
        let Some(site) = self.registry.get(&SourceId::new("mangalib")) else {
            return;
        };
        let filters = self.library.filters.clone();
        self.books.pick_job = Some(self.run(
            cx,
            async move {
                let q = application::catalog::Query {
                    include: vec![tag],
                    ..Default::default()
                };
                q.fetch(site.as_ref(), &filters, 1)
                    .await
                    .ok()
                    .map(|p| p.results)
                    .unwrap_or_default()
            },
            |s, rows, cx| {
                s.books.candidates = rows;
                s.books.pick_job = None;
                if s.section == Section::Picks {
                    s.rebuild_list();
                    if s.active.is_none() {
                        s.refresh_covers(cx)
                    }
                }
            },
        ));
    }
    pub fn folders(&self) -> Vec<String> {
        self.library
            .collection
            .works
            .iter()
            .flat_map(|x| x.folders.iter().cloned())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub fn rebuild_list(&mut self) {
        if self.section == Section::Interests {
            self.rebuild_interests();
            return;
        }
        let ui = &mut self.books;
        if self.section == Section::Calendar {
            (ui.rows, ui.openings) = self
                .library
                .calendar()
                .into_iter()
                .filter(|(t, _)| ui.matches(&t.title))
                .unzip();
        } else if self.section == Section::Dismissed {
            ui.rows = self
                .library
                .collection
                .dismissed
                .iter()
                .rev()
                .filter(|t| ui.matches(&t.title))
                .cloned()
                .collect();
        } else if self.section == Section::Picks {
            if ui.personal.enabled {
                ui.personal.build(&self.library, &mut ui.rows);
                return;
            }
            let (mut reason, rows) = self.library.suggest(
                ui.category,
                self.shelves
                    .iter()
                    .flat_map(|s| s.titles.iter())
                    .filter(|_| self.library.pick_tag(ui.category).is_none())
                    .chain(&ui.candidates),
            );
            reason = i18n::message(&reason);
            if ui.pick_job.is_some() {
                reason.push_str(tr!(" · Finding titles…", " · Подбираем…"))
            } else if rows.is_empty() {
                reason.push_str(tr!(" · No matches yet", " · Пока нет совпадений"))
            }
            ui.reason = reason;
            ui.rows = rows
                .into_iter()
                .filter(|item| !self.library.dismissed(item))
                .collect();
        } else if matches!(self.section, Section::Library | Section::News) {
            let mut works = self
                .library
                .collection
                .works
                .iter()
                .filter(|w| {
                    if w.rating_only() {
                        return false;
                    }
                    if self.section == Section::News {
                        w.watch
                            && !w.waiting()
                            && !w.fresh.is_empty()
                            && self.library.filters.allows(w.item.kind.as_ref())
                    } else {
                        ui.matches(&w.item.title)
                            && ui.filter.is_none_or(|status| status == w.status)
                            && ui.folder.as_ref().is_none_or(|f| w.folders.contains(f))
                    }
                })
                .collect::<Vec<_>>();
            let order = if self.section == Section::News {
                1
            } else {
                ui.sort
            };
            works.sort_by_cached_key(|w| {
                std::cmp::Reverse(match order {
                    1 => w.updated,
                    2 => w
                        .item
                        .rating
                        .as_ref()
                        .and_then(|r| r.parse::<f64>().ok())
                        .map_or(0, |n| (n * 100.) as u64),
                    _ => w.last_read,
                })
            });
            ui.rows = works.into_iter().map(|w| w.item.clone()).collect()
        }
    }
    fn refresh_list(&mut self, cx: &mut Cx) {
        self.offset = 0;
        if self.section == Section::Picks {
            self.request_picks(cx)
        }
        self.rebuild_list();
        self.refresh_covers(cx);
        cx.notify();
    }
    pub(super) fn library_tools(&self, mut content: Div, cx: &mut Cx) -> Div {
        let mut bar = row()
            .id("book-filters")
            .flex_shrink_0()
            .gap_1()
            .overflow_x_scroll();
        match self.section {
            Section::Picks => {
                let active = self.books.personal.enabled;
                bar = bar.child(btn("feed", tr!("My feed", "Моя лента"), active).on_click(
                    cx.listener(|s, _, _, cx| {
                        s.books.personal.enabled = true;
                        s.books.personal.detail = None;
                        s.refresh_list(cx);
                    }),
                ));
                for (i, name) in [
                    tr!("Interests", "По интересам"),
                    tr!("Similar", "Похожие"),
                    tr!("Favorite genre", "Любимый жанр"),
                    tr!("Revisit", "Давно не открывали"),
                    tr!("20+ unread", "В запасе 20+"),
                    tr!("Completed", "Завершённые"),
                ]
                .into_iter()
                .enumerate()
                {
                    bar = bar.child(
                        btn(("pick", i), name, !active && self.books.category == i).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.books.personal.enabled = false;
                                s.books.personal.editing = false;
                                s.books.category = i;
                                s.refresh_list(cx)
                            }),
                        ),
                    );
                }
                if active {
                    let edit = self.books.personal.editing;
                    let top = row().child(bar.flex_1()).child(
                        btn(
                            "custom",
                            if edit {
                                tr!("Done", "Готово")
                            } else {
                                tr!("Customize", "Настроить")
                            },
                            edit,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.books.personal.editing = !edit;
                            s.books.personal.detail = None;
                            s.offset = 0;
                            if edit {
                                s.request_picks(cx);
                            }
                            s.rebuild_list();
                            s.refresh_covers(cx);
                            cx.notify()
                        })),
                    );
                    return content.child(top);
                }
                return content.child(bar).child(label(self.books.reason.clone()));
            }
            Section::Library => {
                bar = bar.child(
                    btn(
                        "all-books",
                        tr!("All", "Все"),
                        self.books.filter.is_none() && self.books.folder.is_none(),
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.books.filter = None;
                        s.books.folder = None;
                        s.refresh_list(cx)
                    })),
                );
                for (i, status) in Status::ALL.into_iter().enumerate() {
                    bar = bar.child(
                        btn(
                            ("status", i),
                            i18n::metadata(status.label()),
                            self.books.filter == Some(status),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.books.filter = (s.books.filter != Some(status)).then_some(status);
                            s.refresh_list(cx)
                        })),
                    )
                }
                let mut extra = row().id("book-order").overflow_x_scroll().flex_shrink_0();
                extra = extra
                    .child(
                        btn(
                            "lib-order",
                            [
                                tr!("Recently read ↓", "Читал недавно ↓"),
                                tr!("Last updated ↓", "Дата обновления ↓"),
                                tr!("Rating ↓", "Рейтинг ↓"),
                            ][self.books.sort],
                            false,
                        )
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.books.sort = (s.books.sort + 1) % 3;
                            s.refresh_list(cx)
                        })),
                    )
                    .child(
                        btn(
                            "activity",
                            tr!("Activity", "Активность"),
                            self.books.calendar,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.books.calendar = !s.books.calendar;
                            cx.notify()
                        })),
                    );
                for (i, f) in self.folders().into_iter().enumerate() {
                    extra = extra.child(
                        btn(
                            ("folder", i),
                            format!("▱  {f}"),
                            self.books.folder.as_ref() == Some(&f),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.books.folder =
                                (s.books.folder.as_ref() != Some(&f)).then(|| f.clone());
                            s.refresh_list(cx)
                        })),
                    )
                }
                content = content.child(bar).child(extra);
                if self.books.calendar {
                    let mut calendar = row().id("days").overflow_x_scroll().flex_shrink_0().gap_1();
                    let day = now() / 86400;
                    let mut total = 0;
                    for week in 0..26 {
                        let mut col = col().gap_1();
                        for d in 0..7 {
                            let ago = 181 - (week * 7 + d);
                            let n = *self
                                .library
                                .collection
                                .activity
                                .get(&(day - ago))
                                .unwrap_or(&0);
                            total += n;
                            let tip = if i18n::russian() {
                                format!("{ago} дн. назад · {n} стр.")
                            } else {
                                let date = match ago {
                                    0 => "Today".to_owned(),
                                    1 => "Yesterday".to_owned(),
                                    _ => format!("{ago} days ago"),
                                };
                                let unit = if n == 1 { "page" } else { "pages" };
                                format!("{date} · {n} {unit}")
                            };
                            col = col.child(
                                div()
                                    .id(("day", ago as usize))
                                    .rounded_sm()
                                    .size(px(10.))
                                    .bg(rgb(match n {
                                        0 => RAISED,
                                        1..=9 => 0x28447b,
                                        10..=29 => 0x3c64b4,
                                        _ => ACCENT,
                                    }))
                                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
                            )
                        }
                        calendar = calendar.child(col)
                    }
                    content = content.child(
                        calendar.child(
                            label(format_ui!(
                                "{total} pages in 26 weeks",
                                "{total} стр. за 26 недель"
                            ))
                            .ml_3(),
                        ),
                    )
                }
            }
            Section::News => {
                content = content.child(
                    bar.child(
                        btn(
                            "check-feed",
                            if self.feed_job.is_some() {
                                tr!("Checking…", "Проверяем…")
                            } else {
                                tr!("Check chapters", "Проверить главы")
                            },
                            false,
                        )
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, _, cx| s.check_feed(cx))),
                    )
                    .child(label(self.feed_status.clone())),
                )
            }
            _ => {}
        }
        content
    }

    pub(super) fn library_edit(&self, t: &Tab, cx: &mut Cx) -> Div {
        let item = self.library.work(&t.seed.id).filter(|w| !w.rating_only());
        let id = t.id;
        let watching = item.is_some_and(|w| w.watch);
        let mut bar = row()
            .flex_wrap()
            .gap_1()
            .child(
                btn(
                    "library-add",
                    item.map_or(
                        tr!("Add to library  +", "В библиотеку  +"),
                        |w| i18n::metadata(w.status.label()),
                    ),
                    self.books.editor == Some(id),
                )
                .bg(rgb(RAISED))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.books.editor = (s.books.editor != Some(id)).then_some(id);
                    s.folder_input.update(cx, |v, cx| v.set_value("", w, cx));
                    cx.notify()
                })),
            )
            .child(
                btn(
                    "watch",
                    if watching {
                        tr!("✓  Following", "✓  Слежу")
                    } else {
                        tr!("Follow", "Следить")
                    },
                    watching,
                )
                .tooltip(|w, cx| {
                    Tooltip::new(tr!(
                        "Get notified when new chapters are available",
                        "Уведомления о новых доступных главах"
                    ))
                    .build(w, cx)
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.change_work(id, cx, |w| {
                        w.watch = !watching;
                        if watching {
                            w.set_wait(0);
                        }
                        w.fresh.clear()
                    })
                })),
            );
        if let Some(item) = item {
            for f in &item.folders {
                bar = bar.child(label(format!("▱  {f}")).max_w_full())
            }
        }
        let mut panel = col()
            .flex_shrink_0()
            .gap_2()
            .child(self.download_options(t, bar, cx))
            .child(self.reminder_options(t, cx));
        if !self.offline.message.is_empty() {
            panel = panel.child(label(self.offline.message.clone()))
        }
        if self.books.editor != Some(id) {
            return panel;
        }
        let mut statuses = row().flex_wrap().gap_1();
        for (i, status) in Status::ALL.into_iter().enumerate() {
            statuses = statuses.child(
                btn(
                    ("book-status", i),
                    i18n::metadata(status.label()),
                    item.is_some_and(|w| w.status == status),
                )
                .on_click(
                    cx.listener(move |s, _, _, cx| s.change_work(id, cx, |w| w.status = status)),
                ),
            );
        }
        let mut folders = row().flex_wrap().gap_1();
        for (i, name) in self.folders().into_iter().enumerate() {
            folders =
                folders.child(
                    btn(
                        ("edit-folder", i),
                        name.clone(),
                        item.is_some_and(|w| w.folders.contains(&name)),
                    )
                    .max_w_full()
                    .overflow_hidden()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.change_work(id, cx, |w| w.toggle_folder(&name))
                    })),
                );
        }
        let add = row()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(Input::new(&self.folder_input)),
            )
            .child(
                btn("new-folder", tr!("Add", "Добавить"), false).on_click(cx.listener(
                    move |s, _, w, cx| {
                        let name = s.folder_input.read(cx).value().trim().to_owned();
                        if name.is_empty() || name.chars().count() > 48 {
                            return;
                        }
                        s.change_work(id, cx, |work| {
                            if !work.folders.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
                                work.toggle_folder(&name)
                            }
                        });
                        s.folder_input.update(cx, |v, cx| v.set_value("", w, cx));
                    },
                )),
            );
        panel = panel
            .child(statuses)
            .child(folders)
            .child(add)
            .bg(rgb(PANEL))
            .p_2()
            .rounded_lg();
        if self.folder_input.read(cx).value().chars().count() > 48 {
            panel = panel.child(label(tr!("Up to 48 characters", "Не больше 48 символов")))
        }
        panel
    }

    pub(super) fn change_work(
        &mut self,
        id: usize,
        cx: &mut Cx,
        edit: impl FnOnce(&mut application::library::Work),
    ) {
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        if let Some(book) = &t.book {
            self.library.track(&t.seed, book);
        }
        let w = self.library.work_mut(&t.seed);
        if let Some(info) = &t.info {
            w.describe(info)
        }
        edit(w);
        self.rebuild_list();
        self.persist(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Section, Shelves, normalized};
    #[test]
    fn library_search_is_local() {
        for s in [
            Section::Library,
            Section::Interests,
            Section::Favorites,
            Section::History,
            Section::Pins,
            Section::Downloads,
        ] {
            assert!(s.mine());
        }
        assert!(!Section::Catalog.mine());
        let mut shelves = Shelves::default();
        assert!(shelves.matches("Клинок возмездия"));
        shelves.local_query = normalized("  ГеРоЮ   не ");
        assert!(shelves.matches("Герою непозволителен отдых"));
        assert!(!shelves.matches("Клинок возмездия"));
    }
}
