use super::*;
mod connections;
mod discovery;
pub(crate) mod editions;
pub(crate) mod home;
pub(crate) mod interests;
pub(crate) mod library;
mod offline;
pub(crate) mod personal;
pub(crate) mod picker;
pub(crate) mod preview;
pub(crate) mod reader;
mod reading;
mod searches;
pub(crate) mod tabs;

const BG: u32 = 0x111216;
const PANEL: u32 = 0x1b1d22;
const RAISED: u32 = 0x282b34;
const TXT: u32 = 0xf4f3f8;
const MUTED: u32 = 0xadb1c2;
const ACCENT: u32 = 0x508cff;
const WARNING_FG: u32 = 0xffa4af;
const WARNING_BG: u32 = 0x562531;

fn warning_term(name: &str) -> bool {
    matches!(
        name.trim()
            .trim_start_matches('#')
            .trim()
            .to_lowercase()
            .as_str(),
        "хентай" | "hentai" | "яой" | "yaoi"
    )
}

fn restriction(paid: bool, opens_at: Option<i64>) -> String {
    let state = if paid {
        tr!("Paid", "Платно")
    } else {
        tr!("Locked", "Закрыто")
    };
    let Some(time) = opens_at.and_then(|ts| time::OffsetDateTime::from_unix_timestamp(ts).ok())
    else {
        return state.to_string();
    };
    // MangaLib schedules releases at midnight Moscow time.
    let time = time.to_offset(time::UtcOffset::from_hms(3, 0, 0).unwrap());
    let date = format!(
        "{:02}.{:02}.{}",
        time.day(),
        time.month() as u8,
        time.year()
    );
    format_ui!("{state} until {date}", "{state} до {date}")
}
fn closed_note(ch: &Entry) -> String {
    restriction(
        ch.editions.iter().all(|e| e.translation.access.paid()),
        ch.next_opening(),
    )
}
fn row() -> Div {
    div().flex().items_center().gap_2().min_w_0()
}
fn col() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
fn label(text: impl Into<SharedString>) -> Div {
    div()
        .truncate()
        .text_color(rgb(MUTED))
        .text_size(px(13.))
        .child(text.into())
}
fn btn(id: impl Into<ElementId>, title: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    button(id, title, active, if active { 0x6c9eff } else { RAISED })
}
fn button(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    active: bool,
    hover_bg: u32,
) -> Stateful<Div> {
    let title = title.into();
    row()
        .id(id)
        .h(px(32.))
        .px_3()
        .flex_shrink_0()
        .justify_center()
        .rounded(px(16.))
        .cursor_pointer()
        .text_size(px(14.))
        .aria_label(title.clone())
        .when(active, |b| {
            b.bg(rgb(ACCENT))
                .text_color(rgb(0xffffff))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |b| b.bg(rgb(hover_bg)))
        .active(|b| b.opacity(0.72))
        .child(title)
}
fn quantity(count: usize, forms: [&str; 3]) -> String {
    let form = match (count % 100, count % 10) {
        _ if !i18n::russian() && count != 1 => forms[2],
        (11..=14, _) => forms[2],
        (_, 1) => forms[0],
        (_, 2..=4) => forms[1],
        _ => forms[2],
    };
    format!("{count} {form}")
}
pub(super) fn source(id: &SourceId) -> String {
    match id.as_str() {
        "slashlib" => "SlashLib",
        "mangalib" => "MangaLib",
        "remanga" => "ReManga",
        "com-x.life" => "Com-X",
        "readmanga" => "ReadManga",
        "mangabuff" => "MangaBuff",
        v => v,
    }
    .into()
}
impl Shell {
    fn update_bar(&self, cx: &mut Cx) -> Div {
        use updates::UpdateProgress::*;
        let mut bar = row()
            .px_4()
            .py_1()
            .bg(rgb(PANEL))
            .flex_shrink_0()
            .justify_end();
        let close = btn("close-update", tr!("Close", "Закрыть"), false).on_click(cx.listener(
            |s, _, _, cx| {
                s.update = Update::Idle;
                cx.notify()
            },
        ));
        match &self.update {
            Update::Idle => {
                bar = bar
                    .child(label(format!("RustyManga {}", updates::CURRENT)))
                    .child(
                        btn(
                            "updates",
                            tr!("Check for updates", "Проверить обновления"),
                            false,
                        )
                        .h(px(24.))
                        .text_size(px(13.))
                        .on_click(cx.listener(|s, _, _, cx| s.check_update(true, cx))),
                    );
            }
            Update::Checking => {
                bar = bar.child(label(tr!("Checking for updates…", "Проверяем обновления…")))
            }
            Update::Offer(v) => {
                let later = v.clone();
                let version = v.clone();
                bar = bar
                    .child(label(format_ui!(
                        "Version {v} available",
                        "Доступна версия {v}"
                    )))
                    .child(
                        btn("later", tr!("Tomorrow", "Завтра"), false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.runtime.spawn(updates::postpone(later.clone()));
                                s.update = Update::Idle;
                                cx.notify()
                            },
                        )),
                    )
                    .child(
                        btn("download", tr!("Update", "Обновить"), true).on_click(
                            cx.listener(move |s, _, _, cx| s.download(version.clone(), cx)),
                        ),
                    );
            }
            Update::Download(progress) => {
                bar = bar.child(label(match progress {
                    Connecting => tr!("Connecting to GitHub…", "Подключение к GitHub…").into(),
                    Verifying => tr!("Verifying signature…", "Проверяем подпись…").into(),
                    Downloading {
                        bytes,
                        bytes_per_second,
                    } => format_ui!(
                        "Downloaded {:.1} MB · {:.1} MB/s",
                        "Загружено {:.1} МБ · {:.1} МБ/с",
                        *bytes as f64 / 1048576.,
                        *bytes_per_second as f64 / 1048576.
                    ),
                }))
            }
            Update::Ready { version, apply } => {
                bar = bar
                    .child(
                        label(format_ui!(
                            "Version {version} ready · Restart to apply",
                            "Версия {version} готова · Осталось перезапустить"
                        ))
                        .min_w_0(),
                    )
                    .when(apply.is_some(), |bar| bar.child(close))
                    .child(
                        btn("restart", tr!("Restart", "Перезапустить"), true)
                            .on_click(cx.listener(|s, _, _, cx| s.restart_for_update(cx))),
                    )
            }
            Update::Restarting => bar = bar.child(label(tr!("Restarting…", "Перезапускаем…"))),
            Update::Message(m) => bar = bar.child(label(m.clone()).min_w_0()).child(close),
        }
        bar
    }
    fn tabs(&self, cx: &mut Cx) -> impl IntoElement {
        let mut bar = row()
            .id("tabs")
            .flex_1()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll)
            .gap_1();
        let home = btn(
            "home",
            tr!("Back to list", "К списку"),
            self.active.is_none(),
        )
        .on_click(cx.listener(|s, _, w, cx| {
            w.focus(&s.focus, cx);
            s.active = None;
            s.books.editor = None;
            s.rebuild_list();
            s.clear_page();
            s.refresh_covers(cx);
            cx.notify()
        }));
        for t in &self.tabs {
            let id = t.id;
            let title = if t.session.temporary() {
                let mode = if t.session == Session::Private {
                    tr!("Private", "Приватно")
                } else {
                    tr!("Sample", "Проба")
                };
                format!("{mode} · {}", t.seed.title)
            } else if t.fixed {
                format!("◆  {}", t.seed.title)
            } else {
                t.seed.title.clone()
            };
            let tip = format_ui!(
                "{title} · Right-click or Shift+F10",
                "{title} · ПКМ или Shift F10"
            );
            let selected = self.active == Some(id);
            bar = bar.child(
                row()
                    .id(("tab", id))
                    .on_drag(
                        tabs::DragTab {
                            id,
                            title: title.clone(),
                        },
                        |drag, _, _, cx| cx.new(|_| drag.clone()),
                    )
                    .drag_over::<tabs::DragTab>(|b, _, _, _| {
                        b.bg(rgb(RAISED)).border_l_2().border_color(rgb(ACCENT))
                    })
                    .on_drop(cx.listener(move |s, drag: &tabs::DragTab, _, cx| {
                        s.move_tab(drag.id, id, cx)
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            s.menu = Some(tabs::Menu::Tab(id, e.position));
                            cx.notify()
                        }),
                    )
                    .min_w(px(78.))
                    .gap_0()
                    .max_w(px(176.))
                    .h(px(32.))
                    .pl_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |b| {
                        b.bg(rgb(RAISED))
                            .text_color(rgb(ACCENT))
                            .border_b_2()
                            .border_color(rgb(ACCENT))
                    })
                    .hover(|b| b.bg(rgb(0x302e40)))
                    .when(self.menu.is_none(), |b| {
                        b.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        w.focus(&s.focus, cx);
                        s.activate(id, cx)
                    }))
                    .child(div().flex_1().truncate().child(title))
                    .child(
                        btn(("close", id), "×", false)
                            .px_2()
                            .aria_label(tr!("Close tab", "Закрыть вкладку"))
                            .tooltip(|w, cx| {
                                Tooltip::new(tr!("Close tab · Ctrl+W", "Закрыть вкладку · Ctrl+W"))
                                    .build(w, cx)
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                s.close(id, cx)
                            })),
                    ),
            )
        }
        col()
            .flex_shrink_0()
            .child(
                TitleBar::new().bg(rgb(PANEL)).child(
                    row()
                        .pl_3()
                        .gap_0()
                        .font_weight(FontWeight::BOLD)
                        .child(img(self.fox.image.clone()).size(px(23.)).mr_2())
                        .child(div().text_color(rgb(ACCENT)).child("Rusty"))
                        .child("Manga"),
                ),
            )
            .when(!self.tabs.is_empty(), |b| {
                b.child(row().px_4().py_2().bg(rgb(PANEL)).child(home).child(bar))
            })
    }
    fn catalog(&self, width: f32, layout: grid::Grid, cx: &mut Cx) -> Div {
        let mut content = col()
            .flex_1()
            .gap_3()
            .px_5()
            .py_4()
            .child(self.navigation(width, cx));
        content = self.filters(content, cx);
        if self.section == Section::Catalog && self.saved_open {
            return content.child(self.saved_searches(cx));
        }
        if self.section == Section::Home {
            return content.child(self.homepage(width, cx));
        }
        if self.section == Section::Sources {
            return content.child(self.sites(cx));
        }
        if self.section == Section::Downloads {
            return content.child(self.downloads(cx));
        }
        content = self.library_tools(content, cx);
        if self.section == Section::Picks && self.books.personal.overview() {
            return content.child(self.personal_feed(width, cx));
        }
        let count = self.count();
        let heading = match self.section {
            Section::Pins => tr!("Bookmarks", "Закладки"),
            Section::Library => tr!("Library", "Библиотека"),
            Section::Interests => tr!("Interests", "Интересы"),
            Section::Calendar => tr!("Unlock calendar", "Календарь разблокировок"),
            Section::Dismissed => tr!("Not interested", "Не интересно"),
            Section::News => tr!("New chapters", "Новые главы"),
            Section::Picks => self.books.personal.heading(),
            Section::Collections => tr!("ReManga collections", "Коллекции ReManga"),
            Section::Shelf => self
                .shelf
                .as_ref()
                .map_or(tr!("Collection", "Подборка"), |s| s.name.as_str()),
            Section::Favorites => tr!("Favorites", "Избранное"),
            Section::History => tr!("Continue reading", "Продолжить чтение"),
            Section::Catalog if self.credit.is_some() => tr!("All works", "Все работы"),
            Section::Catalog if self.query.is_empty() && self.picker.applied.is_empty() => {
                tr!("Catalog", "Каталог")
            }
            _ => tr!("Search results", "Результаты поиска"),
        };
        let heading = self
            .landing
            .similar
            .as_ref()
            .filter(|_| self.section == Section::Catalog)
            .map_or_else(
                || heading.to_string(),
                |prior| format_ui!("More like “{}”", "Ещё как «{}»", prior.seed.title),
            );
        let mut status = row().justify_between().child(
            row()
                .when(
                    self.section == Section::Catalog && self.landing.similar.is_some(),
                    |b| {
                        b.child(
                            btn("return-search", tr!("← Back", "← Назад"), false)
                                .on_click(cx.listener(|s, _, w, cx| s.leave_similar(w, cx))),
                        )
                    },
                )
                .child(
                    div()
                        .text_size(px(21.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(heading),
                )
                .when(self.section == Section::Catalog && self.pending > 0, |b| {
                    b.child(label(tr!("Searching…", "Ищем…")))
                }),
        );
        if self.section == Section::Catalog && !self.failed.is_empty() {
            status = status.child(label(format_ui!(
                "Unavailable · {}",
                "Недоступны · {}",
                self.failed.join(", ")
            )))
        }
        if self.section == Section::Shelf {
            if let Some(i) = self.landing.range {
                if self.shelf_job.is_some() {
                    status = status.child(label(tr!("Checking…", "Проверяем…")))
                } else if self.more_lengths(i) {
                    status = status.child(
                        btn("more-length", tr!("Check more", "Проверить ещё"), false)
                            .on_click(cx.listener(move |s, _, _, cx| s.by_length(i, true, cx))),
                    )
                }
            }
            status = status.child(
                btn("return", tr!("Back to collections", "К подборкам"), false)
                    .on_click(cx.listener(|s, _, _, cx| s.switch(Section::Home, cx))),
            )
        }
        if self.section == Section::Interests {
            status = status.child(self.interests_status(cx));
        }
        if self.section == Section::Dismissed {
            let hidden = self.library.collection.hide_dismissed;
            status = status.child(
                btn(
                    "hide-dismissed",
                    if hidden {
                        tr!("✓ Hide in catalog", "✓ Скрывать в каталоге")
                    } else {
                        tr!("Hide in catalog", "Скрывать в каталоге")
                    },
                    hidden,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.library.collection.hide_dismissed = !s.library.collection.hide_dismissed;
                    s.persist(cx);
                })),
            );
        }
        if self.section == Section::Calendar {
            status = status.child(label(tr!("Moscow time", "Время МСК")));
        }
        content = content.child(status.flex_shrink_0());
        let grid::Grid { columns, size, .. } = layout;
        let mut grid = div()
            .id(("grid", self.search_id + self.offset))
            .when(self.section == Section::Catalog, |b| {
                b.track_scroll(&self.landing.catalog_scroll)
            })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .gap(px(14.))
            .content_start();
        if self.section == Section::Interests {
            grid = grid.child(self.interests_header(width, cx));
        }
        if count <= self.offset
            && ((self.section == Section::Interests && self.books.interests.loading())
                || (self.pending > 0 && self.section == Section::Catalog)
                || (self.section == Section::Shelf && self.shelf_job.is_some())
                || (self.section == Section::Collections && self.loading))
        {
            for _ in 0..columns {
                grid = grid.child(
                    div()
                        .w(px(size))
                        .h(px(size * 1.45))
                        .rounded_lg()
                        .bg(rgb(PANEL)),
                )
            }
        } else if count == 0 {
            grid = grid.child(label(if self.section == Section::Catalog && self.more {
                tr!("No matches yet. Select Next to keep searching.", "Здесь совпадений нет. Нажмите «Далее», чтобы искать дальше.")
            } else if self.section == Section::Catalog && !self.picker.flexible && self.credit.is_none() && self.picker.applied.iter().filter(|f|!f.excluded).count() > 1 {
                tr!("No titles match all filters. Try Flexible in Filters.", "Нет совпадений по всем условиям. В фильтрах можно включить гибкий режим.")
            } else if self.section == Section::Catalog {
                tr!("No results. Check the title or try another tag.", "Ничего не найдено. Проверьте название или попробуйте другой тег.")
            } else {
                match self.section {
                    section if section.mine() && !self.books.local_query.is_empty() => tr!("No matches in this list.", "В этом списке ничего не найдено."),
                    Section::Calendar=>tr!("No upcoming unlock dates for your library.","У глав в библиотеке пока нет дат открытия."),
                    Section::Dismissed=>tr!("Right-click a title to hide it from recommendations.","Нажмите ПКМ по манге и выберите «Не интересно»."),
                    Section::Interests => self.interests_empty(),
                    Section::News => tr!("No new chapters yet.", "Новых глав пока нет."),
                    Section::Library => tr!("Add manga to your library from a title page.", "Добавьте мангу в библиотеку из карточки."),
                    Section::Picks => tr!("Read and save more titles to improve recommendations.", "Читайте и добавляйте тайтлы, чтобы уточнить рекомендации."),
                    Section::Pins => tr!("Select “Bookmark” while reading.", "Нажмите «Закладка» во время чтения."),
                    Section::Shelf if self.landing.range.is_some() => tr!("No matches in this group. Try again or refresh the home shelves.", "В этой группе нет совпадений. Попробуйте ещё или обновите подборки на главной."),
                    Section::Collections | Section::Shelf => {
                        tr!("No titles available. Check your filters or refresh Home.", "Нет доступных тайтлов. Проверьте фильтры или обновите обзор.")
                    }
                    _ => tr!("Open a title from the catalog to get started.", "Откройте мангу из каталога, чтобы начать."),
                }
            }))
        }
        if self.section == Section::Collections {
            for (i, s, item) in self
                .visible_collections()
                .skip(self.offset)
                .take(self.per_page)
            {
                grid = grid.child(self.collection_card(i, s, item, size, cx))
            }
        } else if matches!(self.section, Section::Calendar | Section::Dismissed) {
            for (index, item) in self.list().into_iter().enumerate() {
                grid = grid.child(self.reading_row(index, item, cx));
            }
        } else {
            for (index, item) in self.list().into_iter().enumerate() {
                grid = grid.child(self.poster(index, item, size, cx))
            }
        }
        let mut footer = row().justify_end().flex_shrink_0();
        if self.section == Section::Collections
            && self.has_more
            && count <= self.offset + self.per_page
            && !self.loading
        {
            footer = footer.child(
                btn("more-collections", tr!("Load more", "Загрузить ещё"), false)
                    .on_click(cx.listener(|s, _, _, cx| s.home(s.collection_page + 1, cx))),
            )
        }
        if self.offset > 0 {
            footer = footer.child(btn("prev", tr!("← Back", "← Назад"), false).on_click(
                cx.listener(|s, _, _, cx| {
                    s.landing.catalog_scroll = ScrollHandle::new();
                    s.offset = s.offset.saturating_sub(s.per_page);
                    s.refresh_covers(cx);
                    cx.notify()
                }),
            ))
        }
        if count > self.offset {
            footer = footer.child(label(format_ui!(
                "{}–{} of {}",
                "{}–{} из {}",
                (self.offset + 1).min(count),
                (self.offset + self.per_page).min(count),
                count
            )))
        }
        if count > self.offset + self.per_page
            || (self.section == Section::Catalog && self.more && self.pending == 0)
        {
            footer = footer.child(btn("next", tr!("Next →", "Далее →"), false).on_click(
                cx.listener(|s, _, _, cx| {
                    if s.count() >= s.offset + s.per_page {
                        s.landing.catalog_scroll = ScrollHandle::new();
                        s.offset += s.per_page;
                    }
                    if s.section == Section::Catalog
                        && s.more
                        && s.pending == 0
                        && s.offset + s.per_page > s.count()
                    {
                        s.search_current(s.query.clone(), s.batch + 1, cx)
                    } else {
                        s.refresh_covers(cx);
                        cx.notify()
                    }
                }),
            ))
        }
        content.child(grid).child(footer)
    }
    fn chapters(&self, t: &Tab, cx: &mut Cx) -> Div {
        let Some(book) = t.book.clone() else {
            return col()
                .flex_1()
                .p_4()
                .child(label(tr!("Loading chapters…", "Загружаем главы…")));
        };
        let tab_id = t.id;
        let current = t.chapter;
        let progress = self
            .library
            .find(&t.seed.id)
            .filter(|m| !m.number.is_empty())
            .map(|_| self.progress_page(t) + 1);
        let through = self
            .library
            .work(&t.seed.id)
            .and_then(|w| w.read_through_index(&book));
        let closed = t.rows.closed;
        let visible = t.rows.visible(t.show_closed).cloned();
        let len = visible.as_ref().map_or(book.chapters.len(), |r| r.len());
        let preferred = t.preferred.clone();
        let failed = t.denied.is_some();
        let list = uniform_list(
            ("chapters", t.id),
            len,
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let i = visible.as_ref().map_or(i, |rows| rows[i]);
                        let ch = &book.chapters[i];
                        let number = if let Some(v) = &ch.volume {
                            format!("{v} · {}", ch.number)
                        } else {
                            ch.number.clone()
                        };
                        let read = i != current
                            && ch.accessible()
                            && through.is_some_and(|last| i <= last);
                        let count = ch.editions.len();
                        let anchor = ch
                            .editions
                            .first()
                            .filter(|e| count > 1 || failed || e.translation.access.locked())
                            .cloned();
                        let open = ch
                            .editions
                            .iter()
                            .filter(|v| !v.translation.access.locked())
                            .count();
                        let locked = anchor.clone().filter(|_| open == 0);
                        let note = if open == 0 {
                            closed_note(ch)
                        } else if open < count {
                            format_ui!("{open} of {count} open", "Доступно {open} из {count}")
                        } else if count > 1 {
                            quantity(
                                count,
                                [
                                    tr!("translation", "перевод"),
                                    tr!("translations", "перевода"),
                                    tr!("translations", "переводов"),
                                ],
                            )
                        } else {
                            ch.editions[0].label()
                        };
                        let jump = ch
                            .choices()
                            .map(|(_, v)| v)
                            .find(|e| preferred.as_ref().is_some_and(|p| e.identity() == *p))
                            .or_else(|| ch.editions.iter().find(|e| !e.translation.access.locked()))
                            .or_else(|| ch.editions.first())
                            .and_then(|e| sources::AccountChapter::new(e.clone()));
                        row()
                            .id(("ch", i))
                            .w_full()
                            .h(px(38.))
                            .px_3()
                            .justify_between()
                            .cursor_pointer()
                            .rounded_md()
                            .when(i == current, |b| b.bg(rgb(RAISED)).text_color(rgb(ACCENT)))
                            .hover(|b| b.bg(rgb(0x313344)))
                            .child(
                                div()
                                    .truncate()
                                    .max_w(relative(0.46))
                                    .when(read, |b| b.text_color(rgb(MUTED)))
                                    .child(if read {
                                        format_ui!("✓ Chapter {number}", "✓ Глава {number}")
                                    } else {
                                        format_ui!("Chapter {number}", "Глава {number}")
                                    }),
                            )
                            .when(i == current, |b| {
                                b.when_some(progress, |b, n| {
                                    b.child(label(format_ui!("p. {n}", "с. {n}")))
                                })
                            })
                            .when(anchor.is_none(), |b| {
                                b.child(label(note.clone()).min_w_0().flex_1().text_right())
                            })
                            .when_some(anchor, |b, edition| {
                                b.child(
                                    label(note)
                                        .min_w_0()
                                        .ml_auto()
                                        .text_right()
                                        .id(("versions", i))
                                        .aria_label(tr!("Choose translation", "Выбрать перевод"))
                                        .cursor_pointer()
                                        .py_2()
                                        .text_color(rgb(0xaccaff))
                                        .hover(|b| b.underline())
                                        .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                                            cx.stop_propagation();
                                            s.menu = Some(tabs::Menu::Versions(
                                                tab_id,
                                                Box::new(edition.clone()),
                                                e.position(),
                                            ));
                                            cx.notify()
                                        })),
                                )
                            })
                            .when_some(jump, |b, target| {
                                let tip = format_ui!(
                                    "Open chapter in browser · {}",
                                    "Открыть главу в браузере · {}",
                                    target.page.host_str().unwrap_or_default()
                                );
                                b.child(
                                    btn(("chapter-link", i), "↗", false)
                                        .px_1()
                                        .aria_label(tip.clone())
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(tip.clone()).build(w, cx)
                                        })
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            cx.open_url(target.page.as_str())
                                        }),
                                )
                            })
                            .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                                if let Some(version) = &locked {
                                    s.menu = Some(tabs::Menu::Versions(
                                        tab_id,
                                        Box::new(version.clone()),
                                        e.position(),
                                    ));
                                    cx.notify();
                                } else if let Some((id, start)) = s.offline.select
                                    && id == tab_id
                                {
                                    if start == usize::MAX {
                                        s.offline.select = Some((id, i));
                                        cx.notify()
                                    } else {
                                        s.enqueue(start, i, cx)
                                    }
                                } else {
                                    s.read(i, None, i == current, cx)
                                }
                            }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&t.scroll)
        .flex_1();
        col()
            .flex_1()
            .overflow_hidden()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .child(label(quantity(
                        len,
                        [
                            tr!("chapter", "глава"),
                            tr!("chapters", "главы"),
                            tr!("chapters", "глав"),
                        ],
                    )))
                    .when(len > 0, |b| {
                        b.child(btn("first", tr!("First", "К началу"), false).on_click(
                            cx.listener(|s, _, _, cx| {
                                if let Some(t) = s.tab() {
                                    t.scroll.scroll_to_item(0, ScrollStrategy::Center);
                                    cx.notify()
                                }
                            }),
                        ))
                    })
                    .when(len > 0, |b| {
                        b.child(
                            btn("last", tr!("Last", "К концу"), false).on_click(cx.listener(
                                move |s, _, _, cx| {
                                    if let Some(t) = s.tab() {
                                        t.scroll.scroll_to_item(len - 1, ScrollStrategy::Center);
                                        cx.notify()
                                    }
                                },
                            )),
                        )
                    }),
            )
            .when(t.archive.is_none() && !t.session.temporary(), |b| {
                let enabled = t.rows.exclude;
                let title = tr!("Hide split chapters", "Исключить дробление");
                let tip = tr!(
                    "Hide parts such as 2.1 only when chapter 2 is available in the same volume",
                    "Скрывать части вроде 2.1, только если в том же томе доступна целая глава 2"
                );
                b.child(
                    row()
                        .id("exclude-splits")
                        .h(px(30.))
                        .flex_shrink_0()
                        .px_3()
                        .rounded_md()
                        .aria_label(format!(
                            "{} · {}",
                            title,
                            if enabled {
                                tr!("On", "Вкл.")
                            } else {
                                tr!("Off", "Выкл.")
                            }
                        ))
                        .cursor_pointer()
                        .hover(|r| r.bg(rgb(RAISED)))
                        .active(|r| r.bg(rgb(0x344263)))
                        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                        .child(
                            row()
                                .size(px(16.))
                                .flex_shrink_0()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(if enabled { ACCENT } else { 0x737b90 }))
                                .justify_center()
                                .when(enabled, |r| {
                                    r.bg(rgb(ACCENT)).text_color(rgb(BG)).child("✓")
                                }),
                        )
                        .child(title)
                        .when(enabled && !t.rows.parents.is_empty(), |r| {
                            r.child(label(format!("−{}", t.rows.parents.len())).ml_auto())
                        })
                        .on_click(cx.listener(move |s, _, _, cx| s.toggle_splits(tab_id, cx))),
                )
            })
            .when(closed > 0, |b| {
                let text = if t.show_closed {
                    format_ui!("Hide locked · {closed}", "Скрыть закрытые · {closed}")
                } else {
                    format_ui!("Locked · {closed}", "Закрытые · {closed}")
                };
                b.child(
                    btn("show-closed", text, t.show_closed)
                        .flex_shrink_0()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(t) = s.tab_mut(tab_id) {
                                t.show_closed = !t.show_closed;
                                let row = if t.show_closed {
                                    t.book
                                        .as_ref()
                                        .and_then(|b| {
                                            b.chapters
                                                .iter()
                                                .enumerate()
                                                .position(|(i, ch)| {
                                                    !t.rows.parents.contains_key(&i)
                                                        && !ch.accessible()
                                                })
                                                .map(|i| t.row_position(i))
                                        })
                                        .unwrap_or(0)
                                } else {
                                    t.row_position(t.chapter)
                                };
                                t.scroll.scroll_to_item(row, ScrollStrategy::Center);
                                cx.notify();
                            }
                        })),
                )
            })
            .child(list)
    }
    pub(super) fn reader_width(&self, t: &Tab, width: f32) -> f32 {
        if self.immersive() {
            width
        } else if self.sidebar && width >= 800. && !self.conceal() && t.archive.is_none() {
            width - 302.
        } else {
            width - 24.
        }
    }
    fn book(&self, t: &Tab, width: f32, cx: &mut Cx) -> Div {
        let mut header = row()
            .child(
                btn("back", tr!("← Back", "← Назад"), false)
                    .on_click(cx.listener(|s, _, _, cx| s.back(cx))),
            )
            .child(
                row()
                    .flex_1()
                    .when_some(self.controls.previous, |b, (page, _, _)| {
                        b.child(self.jump_back(page, width < 780., cx))
                    })
                    .when(
                        t.reading.is_some() && (self.controls.previous.is_none() || width >= 920.),
                        |b| {
                            b.child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t.seed.title.clone()),
                            )
                        },
                    ),
            );
        if let (Some(r), Some(book)) = (&t.reading, &t.book) {
            let pinned = self.pinned(t).is_some();
            header = header
                .when(t.archive.is_none(), |b| {
                    b.child(
                        btn(
                            "toggle",
                            tr!("Chapters", "Главы"),
                            self.sidebar && width >= 800.,
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            if w.viewport_size().width < px(800.) {
                                s.back(cx)
                            } else {
                                s.sidebar = !s.sidebar;
                                cx.notify()
                            }
                        })),
                    )
                })
                .child(
                    label(format_ui!(
                        "Ch. {}    {} / {}",
                        "Гл. {}    {} / {}",
                        book.chapters[t.chapter].number,
                        self.progress_page(t) + 1,
                        r.pages.len()
                    ))
                    .flex_shrink_0(),
                )
                .when(t.session.temporary(), |b| {
                    b.child(
                        btn(
                            "keep-reading",
                            if t.session == Session::Private {
                                tr!("Save progress", "Вести историю")
                            } else if width < 830. {
                                tr!("Save", "Сохранить")
                            } else {
                                tr!("Keep reading", "Продолжить читать")
                            },
                            true,
                        )
                        .tooltip(|w, cx| {
                            Tooltip::new(tr!(
                                "Save this position and start recording progress",
                                "Сохранить это место и включить запись прогресса"
                            ))
                            .build(w, cx)
                        })
                        .on_click(cx.listener(|s, _, _, cx| s.keep_reading(cx))),
                    )
                })
                .when(t.archive.is_none() && !t.session.temporary(), |b| {
                    b.child(
                        btn(
                            "pin",
                            if pinned {
                                tr!("✓ Bookmarked", "✓ Закладка")
                            } else {
                                tr!("Bookmark", "Закладка")
                            },
                            pinned,
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.pin(cx))),
                    )
                })
                .child(
                    btn(
                        "settings",
                        tr!("Reader  ▾", "Чтение  ▾"),
                        self.controls.menu,
                    )
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.controls.menu = !s.controls.menu;
                        s.wake(cx);
                        cx.notify()
                    })),
                );
        }
        if t.reading.is_none() {
            header = header.child(label(tr!("About", "О произведении"))).child(
                label(tr!("Chapters and translations", "Главы и переводы"))
                    .w(px(if width < 890. { 233. } else { 301. })),
            )
        }
        let overlay = self.immersive();
        let mut content = col().relative().flex_1().gap_2();
        let mut floating = None;
        if overlay {
            if !self.conceal() {
                floating = Some(
                    header
                        .absolute()
                        .top(px(81.))
                        .left_0()
                        .right_0()
                        .bg(rgb(PANEL))
                        .px_3()
                        .py_1()
                        .occlude(),
                );
            }
        } else {
            content = content.p_3().child(header);
        }
        if let Some(error) = &t.error {
            content = content.child(label(error.clone()).text_color(rgb(0xffbc90)))
        }
        if let Some((original, failed)) = &t.denied
            && let Some(book) = &t.book
            && let Some((n, _)) = book.locate(&original.chapters[*failed].editions[0])
        {
            let mut line = row()
                .id("signed-in")
                .flex_wrap()
                .max_h(px(112.))
                .overflow_y_scroll()
                .flex_shrink_0()
                .child(
                    label(format_ui!(
                        "Chapter {}",
                        "Глава {}",
                        book.chapters[n].number
                    ))
                    .flex_shrink_0(),
                );
            for (i, version) in book.chapters[n].choices() {
                let use_profile = version.translation.access.locked()
                    || original.chapters[*failed].editions.iter().any(|v| {
                        v.chapter.manga_id == version.chapter.manga_id
                            && v.chapter.external_id == version.chapter.external_id
                            && v.translation.external_id == version.translation.external_id
                    });
                let name = if version.translation.access.locked() {
                    format!(
                        "{} · {}",
                        version.label(),
                        restriction(
                            version.translation.access.paid(),
                            version.translation.access.opens_at()
                        )
                    )
                } else {
                    version.label()
                };
                if let Some(target) = sources::AccountChapter::new(version.clone()) {
                    let card = target.buff_title();
                    let site = source(&version.chapter.manga_id.source);
                    let (label, tip) = if card.is_some() {
                        (
                            format_ui!("{site} · title page ↗", "{site} · карточка ↗"),
                            format_ui!(
                                "Open chapter list · {site}",
                                "Открыть список глав · {site}"
                            ),
                        )
                    } else {
                        (
                            format!("{site} ↗"),
                            format_ui!("Open in browser · {name}", "Открыть в браузере · {name}"),
                        )
                    };
                    let url = card.unwrap_or(target.page);
                    line = line.child(
                        btn(("web-chapter", i), label, false)
                            .bg(rgb(RAISED))
                            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                            .on_click(move |_, _, cx| cx.open_url(url.as_str())),
                    );
                }
                let caption = if version.chapter.manga_id.source.as_str() == "mangabuff" {
                    tr!("Check sign-in · MangaBuff", "Проверить вход · MangaBuff").to_owned()
                } else {
                    format_ui!("Read in app · {name}", "В приложении · {name}")
                };
                line = line.child(
                    btn(("profile", i), caption, false)
                        .bg(rgb(RAISED))
                        .max_w_full()
                        .truncate()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.load_chapter(n, Some(i), true, use_profile, cx)
                        })),
                );
            }
            content = content.child(line)
        }
        let loading = || {
            label(tr!(
                "Finding an available translation…",
                "Ищем доступный перевод…"
            ))
        };
        if t.busy && !overlay {
            content = content.child(loading())
        }
        if let (Some(r), Some(book)) = (&t.reading, &t.book) {
            let continuous = self.library.continuous;
            let show = self.sidebar && width >= 800. && !self.conceal() && t.archive.is_none();
            let available = self.reader_width(t, width);
            let spread = self.spread(available) && t.page + 1 < r.pages.len();
            let w = self.page_width(t.page, available);
            let native = self.library.native_size && self.library.zoom == 0;
            let percent = self
                .dimensions(t.page)
                .map(|(original, _)| (w * self.dpi * 100. / original as f32).round() as u32);
            let scale = if self.library.zoom == 0 && !native {
                tr!("Auto", "Авто").to_owned()
            } else {
                percent.map_or_else(|| "…".to_owned(), |p| format!("{p}%"))
            };
            let reset_tip = self.dimensions(t.page).zip(percent).map_or_else(
                || tr!("Fit width · Ctrl+0", "Вписать по ширине · Ctrl 0").to_owned(),
                |((width, height), p)| {
                    format_ui!(
                        "Original {width} × {height} px · shown at {p}% · fit with Ctrl+0",
                        "Оригинал {width} × {height} пкс · показ {p}% · вписать Ctrl 0"
                    )
                },
            );

            let mut page = div()
                .relative()
                .id(("page", self.page_rev))
                .track_scroll(&t.viewport)
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .bg(rgb(0x090a0d))
                .cursor_pointer()
                .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                    let d = e.delta.pixel_delta(px(26.));
                    if e.modifiers.control {
                        s.wheel_zoom(if d.y > px(0.) { 1 } else { -1 }, e.position, cx)
                    } else if e.modifiers.shift {
                        s.scroll_by(0., -f32::from(d.y + d.x), cx)
                    } else {
                        s.wheel(-f32::from(d.y), -f32::from(d.x), cx)
                    }
                    cx.stop_propagation();
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|s, e: &MouseDownEvent, _, cx| {
                        s.controls.scroll = 0.;
                        s.auto = if s.auto.is_some() {
                            None
                        } else {
                            Some((f32::from(e.position.y), std::time::Instant::now()))
                        };
                        cx.notify()
                    }),
                )
                .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                    if s.auto.take().is_some() {
                        cx.notify();
                        return;
                    }
                    if let Some(t) = s.tab() {
                        let bounds = t.viewport.bounds();
                        let relative_x = f32::from(e.position().x - bounds.origin.x)
                            / f32::from(bounds.size.width).max(1.);
                        if let Some(delta) = click_direction(relative_x) {
                            s.turn(delta, cx)
                        } else {
                            s.toggle_tools(cx)
                        }
                    }
                }));
            let snap = |v: f32| (v * self.dpi).round() / self.dpi;
            let viewport = f32::from(t.viewport.bounds().size.height);
            let mut y = -t.y * w;
            let end = if continuous {
                r.pages.len()
            } else {
                t.page + 1 + usize::from(spread)
            };
            'pages: for i in t.page..end {
                if continuous && viewport > 0. && y >= viewport {
                    break;
                }
                let w = self.page_width(i, available);
                let offset = ((w - available) * 0.5).max(0.);
                let x = if spread {
                    y = -t.y * w;
                    snap(if i == t.page {
                        (available + self.page_gap()) * 0.5
                    } else {
                        (available - self.page_gap()) * 0.5 - w
                    })
                } else {
                    snap((available - w) * 0.5 - (t.x * w).clamp(-offset, offset))
                };
                if let Some(tiles) = self.pages.get(&i) {
                    for tile in tiles {
                        if viewport > 0. && y >= viewport {
                            if spread {
                                break;
                            }
                            break 'pages;
                        }
                        let next = y + w * tile.ratio;
                        if next > 0. && snap(next) > snap(y) {
                            page = page.child(
                                img(tile.image.clone())
                                    .object_fit(ObjectFit::Fill)
                                    .absolute()
                                    .left(px(x))
                                    .top(px(snap(y)))
                                    .w(px(w))
                                    .h(px(snap(next) - snap(y))),
                            )
                        }
                        y = next;
                    }
                    if continuous {
                        y += self.page_gap();
                    }
                } else {
                    let mut skeleton = col()
                        .absolute()
                        .top(px(y.max(0.)))
                        .left(px(if spread && i == t.page {
                            available * 0.5
                        } else {
                            0.
                        }))
                        .w(px(if spread { available * 0.5 } else { available }))
                        .h(px(540.))
                        .p_5()
                        .items_center()
                        .gap_3()
                        .bg(rgb(PANEL));
                    if let Some(error) = self.errors.get(&i) {
                        skeleton = skeleton.child(label(i18n::message(error))).child(
                            btn("retry", tr!("Retry", "Повторить"), true).on_click(cx.listener(
                                move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.errors.remove(&i);
                                    s.show_page(cx)
                                },
                            )),
                        )
                    } else {
                        skeleton = skeleton
                            .child(label(format_ui!(
                                "Loading page {}…",
                                "Загрузка страницы {}…",
                                i + 1
                            )))
                            .child(div().w_full().h(px(165.)).rounded_lg().bg(rgb(RAISED)))
                            .child(
                                row()
                                    .gap_3()
                                    .w_full()
                                    .child(div().flex_1().h(px(220.)).rounded_lg().bg(rgb(RAISED)))
                                    .child(div().flex_1().h(px(220.)).rounded_lg().bg(rgb(RAISED))),
                            )
                    }
                    page = page.child(skeleton);
                    break;
                }
            }
            if self.controls.options.night > 0 {
                let tint = if self.controls.options.night == 1 {
                    0x451b0040
                } else {
                    0x26100176
                };
                page = page.child(div().absolute().inset_0().bg(rgba(tint)));
            }
            if self.auto.is_some() && !self.conceal() {
                page = page.child(
                    label(tr!(
                        "↕   Auto-scroll   ·   Middle-click to stop",
                        "↕   Автопрокрутка   ·   СКМ для остановки"
                    ))
                    .absolute()
                    .top_2()
                    .left_2()
                    .bg(rgb(PANEL))
                    .p_2()
                    .rounded_lg(),
                )
            }
            let at_end = t.archive.is_none()
                && !t.busy
                && t.error.is_none()
                && if continuous {
                    self.strip_finished(t)
                } else {
                    t.page + 1 + usize::from(spread) == r.pages.len()
                        && self.pages.contains_key(&(r.pages.len() - 1))
                };
            if continuous && self.controls.scrolled.is_some() && self.controls.hovering.is_none() {
                page = page.child(
                    label(format!("{} / {}", self.progress_page(t) + 1, r.pages.len()))
                        .absolute()
                        .bottom(px(26.))
                        .right_2()
                        .rounded_md()
                        .bg(rgba(0x11151cdd))
                        .text_color(rgb(TXT))
                        .px_2()
                        .py_1(),
                );
            }
            if let Some(i) = self.controls.hovering.filter(|_| !self.conceal()) {
                let mut tip = col()
                    .absolute()
                    .bottom(px(if overlay { 24. } else { 8. }))
                    .left(px(((i as f32 + 0.5) / r.pages.len() as f32
                        * (available - 150.))
                        .max(0.)))
                    .bg(rgb(PANEL))
                    .p_2()
                    .rounded_lg()
                    .gap_1();
                if let Some((_, texture)) = &self.controls.sample {
                    tip = tip.child(
                        img(texture.image.clone())
                            .w(px(128.))
                            .h(px((texture.ratio * 128.).min(190.)))
                            .object_fit(ObjectFit::Contain),
                    );
                }
                page = page.child(tip.child(label(format_ui!("Page {}", "Страница {}", i + 1))));
            }
            let view = row()
                .relative()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .when(show && !overlay, |b| {
                    b.child(col().w(px(270.)).child(self.chapters(t, cx)))
                })
                .child(
                    col()
                        .id("reader-area")
                        .track_scroll(&self.controls.reader_area)
                        .flex_1()
                        .when(show && !overlay, |b| b.min_w_0())
                        .child(page)
                        .when(at_end && !self.conceal(), |b| {
                            b.child(
                                self.chapter_end(t, book, cx)
                                    .when(overlay, |b| b.mb(px(18.))),
                            )
                        }),
                )
                .when(show && overlay, |b| {
                    b.child(
                        col()
                            .absolute()
                            .top(px(127.))
                            .bottom(px(24.))
                            .left_1()
                            .w(px(270.))
                            .rounded_lg()
                            .bg(rgb(PANEL))
                            .occlude()
                            .child(self.chapters(t, cx)),
                    )
                })
                .when(self.controls.menu, |b| {
                    b.child(self.reader_menu(t, scale, reset_tip, cx))
                });
            return content
                .child(view)
                .when(overlay && t.busy, |b| {
                    b.child(
                        loading()
                            .absolute()
                            .bottom_6()
                            .right_3()
                            .bg(rgb(PANEL))
                            .rounded_lg()
                            .px_3()
                            .py_1(),
                    )
                })
                .when_some(floating, |b, h| b.child(h))
                .when(!self.conceal(), |b| {
                    b.child(self.progress(t, r.pages.len(), cx).when(overlay, |p| {
                        p.absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(18.))
                            .bg(rgb(PANEL))
                            .occlude()
                    }))
                });
        }
        let started = !t.session.temporary()
            && self
                .library
                .find(&t.seed.id)
                .is_some_and(|m| !m.number.is_empty());
        let small = width < 890.;
        let poster_width = if small { 146. } else { (width * 0.2).min(242.) };
        let mut info = col()
            .w(px(poster_width))
            .flex_shrink_0()
            .gap_2()
            .child(self.cover(&t.seed, poster_width, poster_width * 1.49));
        if let Some(book) = &t.book {
            if let Some(ch) = book.chapters.get(t.chapter) {
                let index = t.chapter;
                info = info.child(
                    btn(
                        "start",
                        if !ch.accessible() {
                            closed_note(ch)
                        } else if started {
                            if small {
                                tr!("Continue", "Продолжить").to_string()
                            } else {
                                format_ui!("Continue · {}", "Продолжить · {}", ch.number)
                            }
                        } else {
                            tr!("Start", "Начать").into()
                        },
                        true,
                    )
                    .h(px(40.))
                    .on_click(cx.listener(move |s, _, _, cx| s.read(index, None, true, cx))),
                )
            } else {
                let seed = t.seed.clone();
                let id = t.id;
                let session = t.session;
                info = info.child(
                    btn("reload", tr!("Reload", "Загрузить снова"), true).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.tabs.retain(|tab| tab.id != id);
                            if session.temporary() {
                                let mode = if session == Session::Trial {
                                    Session::TrialPending
                                } else {
                                    session
                                };
                                s.temporary_tab(seed.clone(), mode, cx)
                            } else {
                                s.open(seed.clone(), cx)
                            }
                        },
                    )),
                )
            }
        }
        let favorite = self.library.find(&t.seed.id).is_some_and(|m| m.favorite);
        if t.session.temporary() {
            info = info.child(
                btn(
                    "end-private",
                    tr!("Exit private mode", "Вести историю"),
                    false,
                )
                .bg(rgb(RAISED))
                .on_click(cx.listener(|s, _, _, cx| s.keep_reading(cx))),
            );
        } else if t.book.as_ref().is_some_and(|b| !b.chapters.is_empty()) {
            let seed = t.seed.clone();
            info = info
                .child(
                    btn("private-read", tr!("Read privately", "Приватно"), false)
                        .tooltip(|w, cx| {
                            Tooltip::new(tr!(
                                "Choose a chapter without saving progress",
                                "Выбрать главу без сохранения прогресса"
                            ))
                            .build(w, cx)
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.temporary_tab(seed.clone(), Session::Private, cx)
                        })),
                )
                .child(
                    btn(
                        "favorite",
                        if favorite {
                            tr!("★  In favorites", "★  В избранном")
                        } else {
                            tr!("Add to favorites", "В избранное")
                        },
                        false,
                    )
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| s.record(true, cx))),
                );
        }
        if let Some(site) = self.registry.get(&t.seed.id.source) {
            let path = match t.seed.id.source.as_str() {
                "slashlib" | "mangalib" => "ru/manga/",
                "remanga" => "manga/",
                _ => "",
            };
            let url = format!(
                "{}{}{}",
                site.referer(),
                path,
                t.seed.id.external_id.trim_start_matches('/')
            );
            info = info.child(
                btn("web", tr!("Website ↗", "На сайте ↗"), false)
                    .tooltip(|w, cx| {
                        Tooltip::new(tr!(
                            "Sign in and verify your age on the website",
                            "Вход и подтверждение возраста на сайте"
                        ))
                        .build(w, cx)
                    })
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        let cover = info;
        let mut info = col()
            .gap_3()
            .flex_1()
            .when(small, |b| b.w_full().flex_none())
            .child(
                label(format!(
                    "{}   ·   {}",
                    source(&t.seed.id.source),
                    discovery::meta(&t.seed)
                ))
                .text_color(rgb(self
                    .backdrop
                    .as_ref()
                    .map_or(0x92bdff, |(_, accent)| *accent))),
            )
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(29.))
                    .font_weight(FontWeight::BOLD)
                    .child(t.seed.title.clone()),
            )
            .when_some(
                t.info
                    .as_ref()
                    .and_then(|d| d.english_title.clone())
                    .or_else(|| t.seed.english_title.clone()),
                |b, v| b.child(label(v)),
            );
        if t.session.temporary() {
            info = info.child(
                label(if t.session == Session::Private {
                    tr!(
                        "Private • Progress is not saved",
                        "Приватно · Прогресс не сохраняется"
                    )
                } else if t.discovering && t.session == Session::TrialPending {
                    tr!(
                        "Finding the first available chapter…",
                        "Ищем первую доступную главу…"
                    )
                } else {
                    tr!(
                        "Sample · Progress is not saved",
                        "Проба · Прогресс не сохраняется"
                    )
                })
                .text_color(rgb(0x9ec5ff)),
            );
        } else if t.archive.is_none() {
            info = info.child(self.score_bar(t, cx));
        }
        if started
            && let Some(book) = &t.book
            && let Some(ch) = book.chapters.get(t.chapter)
        {
            let last = self
                .library
                .work(&t.seed.id)
                .and_then(|w| w.read_through_index(book))
                .unwrap_or(t.chapter)
                .max(t.chapter);
            let next = book
                .chapters
                .iter()
                .enumerate()
                .skip(last + 1)
                .filter(|(i, ch)| !t.rows.parents.contains_key(i) && ch.accessible())
                .count();
            let mut spot = col().rounded_xl().bg(rgb(0x1e2b43)).p_3().gap_1().child(
                div().font_weight(FontWeight::SEMIBOLD).child(format_ui!(
                    "Chapter {}  ·  Page {}",
                    "Глава {}  ·  Стр. {}",
                    ch.number,
                    t.page + 1
                )),
            );
            if next > 0 {
                spot = spot.child(label(format_ui!(
                    "Unread · {}",
                    "В запасе {}",
                    quantity(
                        next,
                        [
                            tr!("chapter", "глава"),
                            tr!("chapters", "главы"),
                            tr!("chapters", "глав")
                        ]
                    )
                )))
            }
            info = info.child(spot)
        }
        if let Some(details) = &t.info {
            if let Some(d) = details
                .description
                .as_ref()
                .filter(|d| !d.trim().is_empty())
            {
                let id = t.id;
                let expanded = self.landing.description == Some(id);
                let full = d.replace("**", "");
                let mut intro = col()
                    .flex_shrink_0()
                    .gap_1()
                    .rounded_xl()
                    .bg(rgb(PANEL))
                    .p_2();
                let short = full.chars().count() > 210;
                if expanded || !started {
                    let text = if !expanded && short {
                        format!("{}…", full.chars().take(210).collect::<String>().trim_end())
                    } else {
                        full
                    };
                    intro = intro.child(div().px_1().line_height(px(22.)).child(text))
                }
                if started || short {
                    intro = intro.child(
                        row().child(
                            btn(
                                "description",
                                if expanded {
                                    tr!("Show less", "Свернуть")
                                } else if started {
                                    tr!("Show description", "Показать описание")
                                } else {
                                    tr!("Read more", "Читать полностью")
                                },
                                false,
                            )
                            .text_color(rgb(0x9ec5ff))
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.landing.description = (!expanded).then_some(id);
                                    cx.notify()
                                },
                            )),
                        ),
                    )
                }
                info = info.child(intro);
            }
            let facets = self.picker.similar_facets(details);
            if !facets.is_empty() {
                let reason = facets
                    .iter()
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let seed = t.seed.clone();
                info = info.child(
                    row()
                        .flex_wrap()
                        .child(
                            btn("similar", tr!("Similar →", "Похожее →"), false)
                                .bg(rgb(0x233555))
                                .text_color(rgb(0xbbd8ff))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.similar_to(seed.clone(), facets.clone(), w, cx);
                                })),
                        )
                        .child(label(reason).min_w_0().max_w_full()),
                );
            }
        }
        if t.discovering {
            info = info.child(label(tr!("Checking translations…", "Сверяем переводы…")))
        }
        if let Some(book) = &t.book
            && !book.source_counts.is_empty()
        {
            let mut sites = row().flex_wrap().gap_1();
            for (site, count) in &book.source_counts {
                sites = sites.child(
                    div()
                        .flex_shrink_0()
                        .rounded_md()
                        .bg(rgb(RAISED))
                        .px_2()
                        .py_1()
                        .text_size(px(13.))
                        .child(format!("{} · {count}", source(site))),
                );
            }
            if !t.discovering && !book.unavailable.is_empty() {
                let id = t.id;
                let message = book
                    .unavailable
                    .iter()
                    .map(source)
                    .collect::<Vec<_>>()
                    .join(", ");
                sites = sites.child(
                    btn(
                        "retry-chapters",
                        format_ui!("Retry · {}", "Повторить · {}", book.unavailable.len()),
                        false,
                    )
                    .tooltip(move |w, cx| {
                        Tooltip::new(format_ui!(
                            "No response · {message}",
                            "Не ответили · {message}"
                        ))
                        .build(w, cx)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| s.retry_chapters(id, cx))),
                );
            }
            info = info.child(sites);
        }
        if !t.session.temporary() {
            info = info
                .child(self.edition_panel(t, cx))
                .child(self.library_edit(t, cx));
        }
        if let Some(details) = &t.info {
            if !details.credits.is_empty() {
                let id = t.id;
                let mut links = col().gap_1().flex_shrink_0();
                for (i, c) in details.credits.iter().enumerate().take(if t.all_credits {
                    usize::MAX
                } else {
                    4
                }) {
                    let site = details.id.source.clone();
                    let credit = c.clone();
                    let hint = format_ui!("All works · {}", "Все работы · {}", credit.name);
                    links = links.child(
                        row()
                            .child(label(i18n::metadata(credit.role.label())).flex_shrink_0())
                            .child(
                                row()
                                    .id(("credit", i))
                                    .cursor_pointer()
                                    .rounded_md()
                                    .px_2()
                                    .py_1()
                                    .aria_label(hint.clone())
                                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                                    .hover(|b| b.bg(rgb(RAISED)))
                                    .active(|b| b.opacity(0.75))
                                    .child(label(credit.name.clone()).text_color(rgb(0xa7caff)))
                                    .child(label("↗").flex_shrink_0())
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.input.update(cx, |f, cx| f.set_value("", w, cx));
                                        s.picker.applied.clear();
                                        s.credit = Some((site.clone(), credit.clone()));
                                        s.search_current(String::new(), 1, cx)
                                    })),
                            ),
                    );
                }
                if details.credits.len() > 4 {
                    links = links.child(
                        btn(
                            "more-credits",
                            if t.all_credits {
                                tr!("Show less", "Свернуть").into()
                            } else {
                                format_ui!("More  +{}", "Ещё  +{}", details.credits.len() - 4)
                            },
                            false,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(t) = s.tab_mut(id) {
                                t.all_credits = !t.all_credits
                            }
                            cx.notify()
                        })),
                    );
                }
                info = info.child(links);
            }
            for (slot, (kind, title, names)) in [
                (
                    FacetKind::Genre,
                    tr!("Genres", "Жанры"),
                    details.genres.iter().map(|g| &g.name).collect::<Vec<_>>(),
                ),
                (
                    FacetKind::Tag,
                    tr!("Tags", "Теги"),
                    details.tags.iter().map(|t| &t.name).collect::<Vec<_>>(),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if names.is_empty() {
                    continue;
                }
                let mut terms = names
                    .into_iter()
                    .map(|name| {
                        let selected = !self.section.mine()
                            && self.picker.applied.iter().any(|f| {
                                !f.excluded
                                    && f.facet.kind == kind
                                    && normalized(&f.facet.name) == normalized(name)
                            });
                        (name, selected, warning_term(name))
                    })
                    .collect::<Vec<_>>();
                terms.sort_by_key(|&(_, selected, warning)| (!warning, !selected));
                let limit = terms
                    .iter()
                    .take_while(|&&(_, selected, warning)| selected || warning)
                    .count()
                    .max(8);
                let id = t.id;
                let expanded = self.picker.expanded[slot] == Some(id);
                let mut line = row()
                    .w_full()
                    .flex_wrap()
                    .gap_1()
                    .child(label(title).mr_1());
                for (i, (name, selected, warning)) in terms
                    .iter()
                    .copied()
                    .take(if expanded { terms.len() } else { limit })
                    .enumerate()
                {
                    let seed = t.seed.clone();
                    let facet = Facet {
                        kind,
                        name: name.clone(),
                    };
                    let text = if selected {
                        format!("✓ {name}")
                    } else {
                        name.clone()
                    };
                    let text = if warning { format!("!  {text}") } else { text };
                    line = line.child(
                        {
                            let key = (if slot == 0 { "genre" } else { "tag" }, i);
                            if warning {
                                button(key, text, selected, 0x74303e)
                                    .bg(rgb(WARNING_BG))
                                    .text_color(rgb(WARNING_FG))
                            } else {
                                btn(key, text, selected)
                                    .when(!selected, |b| b.bg(rgb(PANEL)).text_color(rgb(0xa7caff)))
                            }
                        }
                        .max_w_full()
                        .overflow_hidden()
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.similar_to(seed.clone(), vec![facet.clone()], w, cx);
                        })),
                    );
                }
                if terms.len() > limit {
                    line = line.child(
                        btn(
                            ("more-terms", slot),
                            if expanded {
                                tr!("Show less", "Свернуть").into()
                            } else {
                                format_ui!("More +{}", "Ещё +{}", terms.len() - limit)
                            },
                            false,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.picker.expanded[slot] = (!expanded).then_some(id);
                            cx.notify()
                        })),
                    );
                }
                info = info.child(line);
            }
        }
        let mut summary = if small {
            col().items_center()
        } else {
            row().items_start()
        };
        summary = summary.gap_5().p_2().child(cover).child(info);
        content.child(
            row()
                .items_stretch()
                .min_h_0()
                .flex_1()
                .child(
                    col()
                        .id(("summary", t.id))
                        .flex_1()
                        .overflow_y_scroll()
                        .child(summary.flex_shrink_0()),
                )
                .child(
                    col()
                        .w(px(if small { 260. } else { 328. }))
                        .bg(rgb(PANEL))
                        .rounded_xl()
                        .p_2()
                        .child(self.chapters(t, cx)),
                ),
        )
    }
}
impl Render for Shell {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        for img in self.trash.drain(..) {
            cx.drop_image(img, Some(w))
        }
        if self.connection.pairing.code.is_some()
            && (self.section != Section::Sources || self.active.is_some() || !w.is_window_active())
        {
            self.hide_pairing();
        }
        self.dpi = w.scale_factor();
        self.animate(w, cx);
        if self.active.is_some() || self.menu.is_some() || self.picker.open || !w.is_window_active()
        {
            self.preview.dismiss();
        }
        let width = f32::from(w.viewport_size().width);
        self.decode_visible(width, f32::from(w.viewport_size().height), cx);
        let layout = self.fit_grid(width, f32::from(w.viewport_size().height), cx);
        let body = if let Some(t) = self.tab() {
            self.book(t, width, cx)
        } else {
            self.catalog(width, layout, cx)
        };
        col()
            .size_full()
            .bg(rgb(BG))
            .relative()
            .when_some(
                self.backdrop
                    .as_ref()
                    .filter(|_| self.tab().is_some_and(|t| t.reading.is_none())),
                |b, (image, _)| {
                    b.child(
                        img(image.image.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .opacity(0.27),
                    )
                },
            )
            .when(self.library.snow, |root| root.child(self.snow.clone()))
            .text_color(rgb(TXT))
            .text_size(px(15.))
            .track_focus(&self.focus)
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if s.auto.is_some() {
                    cx.notify();
                }
                s.move_seek(e.position.x, cx);
                s.pointer(e.position, w.viewport_size(), cx)
            }))
            .on_any_mouse_down(cx.listener(|s, _, _, cx| {
                if !s.preview.over_panel() && s.preview.dismiss() {
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|s, _, _, cx| {
                if s.preview.dismiss() {
                    cx.notify();
                }
            }))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && s.preview.dismiss() {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if s.saved_open && s.active.is_none() && !s.picker.open && s.menu.is_none() {
                    if e.keystroke.key == "escape" {
                        s.toggle_searches(w, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if e.keystroke.key == "enter" && s.search_name.focus_handle(cx).is_focused(w) {
                        s.save_search(w, cx);
                        cx.stop_propagation();
                        return;
                    }
                }
                s.picker_keys(e, w, cx)
            }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.picker.open {
                    return;
                }
                let key = e.keystroke.key.as_str();
                let ctrl = e.keystroke.modifiers.control;
                if key == "escape" && s.connection.pairing.code.is_some() {
                    s.hide_pairing();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if key == "escape" && s.editions.tab.take().is_some() {
                    s.editions.cancel();
                    w.focus(&s.focus, cx);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if key == "escape" && s.menu.take().is_some() {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if key == "f10"
                    && e.keystroke.modifiers.shift
                    && let Some(id) = s.active
                {
                    s.menu = Some(tabs::Menu::Tab(id, point(px(110.), px(74.))));
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if ctrl && e.keystroke.modifiers.shift && key.eq_ignore_ascii_case("t") {
                    w.focus(&s.focus, cx);
                    s.reopen_closed(cx);
                    cx.stop_propagation();
                    return;
                }
                if ctrl && key == "k" {
                    s.menu = if s.menu.is_none() {
                        Some(tabs::Menu::Commands)
                    } else {
                        None
                    };
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if !ctrl && s.reader_key(key, w, cx) {
                    cx.stop_propagation();
                    return;
                }
                match key {
                    "w" if ctrl => {
                        if let Some(id) = s.active {
                            s.close(id, cx)
                        }
                    }
                    "tab" if ctrl && !s.tabs.is_empty() => {
                        let i = s
                            .tabs
                            .iter()
                            .position(|t| Some(t.id) == s.active)
                            .map_or(0, |i| (i + 1) % s.tabs.len());
                        s.activate(s.tabs[i].id, cx)
                    }
                    "f" if ctrl => {
                        if s.active.is_none() && s.section.mine() {
                            w.focus(&s.library_input.focus_handle(cx), cx)
                        } else {
                            s.switch(Section::Catalog, cx);
                            w.focus(&s.input.focus_handle(cx), cx)
                        }
                    }
                    "escape" if s.books.editor.is_some() => {
                        s.books.editor = None;
                        w.focus(&s.focus, cx);
                        cx.notify()
                    }
                    "escape" if s.auto.take().is_some() => cx.notify(),
                    "escape"
                        if s.active.is_none()
                            && s.section == Section::Catalog
                            && s.landing.similar.is_some() =>
                    {
                        s.leave_similar(w, cx)
                    }
                    "=" | "+" if ctrl => s.zoom(1, cx),
                    "-" if ctrl => s.zoom(-1, cx),
                    "0" if ctrl => s.zoom(0, cx),
                    "1" if ctrl && s.tab().is_some_and(|t| t.reading.is_some()) => {
                        s.native_zoom(cx)
                    }
                    "down" if s.active.is_some() => s.scroll_by(90., 0., cx),
                    "up" if s.active.is_some() => s.scroll_by(-90., 0., cx),
                    "space" | "pagedown" if s.active.is_some() => s.scroll_by(440., 0., cx),
                    "pageup" if s.active.is_some() => s.scroll_by(-440., 0., cx),
                    "escape" => {
                        w.focus(&s.focus, cx);
                        s.back(cx)
                    }
                    "left" if s.library.continuous && s.active.is_some() => s.turn(-1, cx),
                    "right" if s.library.continuous && s.active.is_some() => s.turn(1, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .when(!self.immersive(), |b| b.child(self.tabs(cx)))
            .when(
                self.save_error.load(std::sync::atomic::Ordering::Relaxed),
                |b| {
                    b.child(
                        label(tr!(
                            "Couldn’t save your library. Check the RustyManga folder.",
                            "Не удалось сохранить библиотеку. Проверьте папку RustyManga."
                        ))
                        .text_color(rgb(0xffbc90)),
                    )
                },
            )
            .child(body.with_animation(
                (
                    "screen",
                    self.active.map_or(self.section as usize, |id| id + 32),
                ),
                Animation::new(std::time::Duration::from_millis(125)),
                |b, delta| b.opacity(0.82 + 0.18 * delta),
            ))
            .when(self.immersive() && !self.conceal(), |b| {
                b.child(
                    col()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .occlude()
                        .child(self.tabs(cx)),
                )
            })
            .when(
                self.active.is_none()
                    || (!self.immersive() && self.update.show_in_tab(self.automatic_updates)),
                |b| b.child(self.update_bar(cx)),
            )
            .children(self.preview_panel(w, cx))
            .when(self.picker.open && self.active.is_none(), |b| {
                b.child(self.picker_overlay(w.viewport_size(), cx))
            })
            .when_some(self.menu.as_ref(), |b, menu| {
                b.child(self.menu_view(menu, w.viewport_size(), cx))
            })
    }
}

pub(super) struct Snow(pub std::time::Instant);
impl Render for Snow {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if w.is_window_active() {
            w.request_animation_frame()
        }
        let secs = self.0.elapsed().as_secs_f32();
        let size = w.viewport_size();
        let width = f32::from(size.width).max(1.);
        let h = f32::from(size.height).max(1.);
        let mut layer = div().absolute().inset_0().overflow_hidden();
        for i in 0..28 {
            let n = i as f32;
            let x = ((n * 0.618).fract() * width + 15. * (secs * 0.7 + n).sin()).rem_euclid(width);
            let y = (n * 133. + secs * (32. + (i % 5) as f32 * 8.)).rem_euclid(h);
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .text_size(px(9. + (i % 3) as f32 * 3.))
                    .text_color(rgba(0xffffff75))
                    .child(if i % 3 == 0 { "❄︎" } else { "•" }),
            );
        }
        layer
    }
}

#[cfg(test)]
mod tests {
    use super::{restriction, visible_position};
    #[test]
    fn chapter_parts_are_skipped_in_both_directions_even_when_showing_locked() {
        let rows = super::ChapterRows {
            exclude: true,
            parents: [(2, 1), (3, 1), (4, 1)].into(),
            all: Some([0, 1, 5, 6].into()),
            open: Some([0, 1, 5].into()),
            closed: 1,
        };
        assert_eq!(rows.visible(false).unwrap().as_ref(), [0, 1, 5]);
        assert_eq!(rows.visible(true).unwrap().as_ref(), [0, 1, 5, 6]);
        assert_eq!(rows.adjacent(1, 1, 7), Some(5));
        assert_eq!(rows.adjacent(5, -1, 7), Some(1));
        assert_eq!(rows.adjacent(1, 1, 5), None);
        assert_eq!(rows.resume(3, 14), (1, 0));
        assert_eq!(rows.resume(5, 14), (5, 14));
    }

    #[test]
    fn chapter_visibility_and_dates() {
        let open = [1, 3, 5];
        assert_eq!(visible_position(Some(&open), 3), 1);
        assert_eq!(visible_position(Some(&open), 6), 2);
        assert_eq!(visible_position(Some(&[]), 4), 0);
        assert_eq!(visible_position(None, 3), 3);
        assert!(restriction(true, Some(1798750800)).ends_with("01.01.2027"));
    }
}
