use super::*;
use application::library::SavedTab;

#[derive(Clone)]
pub(super) struct DragTab {
    pub id: usize,
    pub title: String,
}
impl Render for DragTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(166.))
            .truncate()
            .rounded_md()
            .p_2()
            .bg(rgb(RAISED))
            .text_color(rgb(TXT))
            .child(self.title.clone())
    }
}
pub(crate) struct Closed {
    index: usize,
    saved: SavedTab,
    // Local archives only contain a file index, and don't have an online source to reopen.
    local: Option<Box<Tab>>,
}
pub(crate) enum Menu {
    Commands,
    Home(Point<Pixels>),
    Versions(usize, Box<Edition>, Point<Pixels>),
    Tab(usize, Point<Pixels>),
    Work(SearchResult, Point<Pixels>),
}
impl Shell {
    pub fn remember_closed(&mut self, index: usize, cx: &mut Cx) {
        let t = self.tabs.remove(index);
        if t.session.temporary() {
            return;
        }
        if t.archive.is_none() {
            self.queue_account_sync(cx);
        }
        let saved = SavedTab {
            item: t.seed.clone(),
            pinned: t.fixed,
            reading: t.reading.is_some() || t.reopen || t.jump.is_some(),
        };
        self.closed.retain(|c| c.saved.item.id != t.seed.id);
        if self.closed.len() >= 10 {
            self.closed.remove(0);
        }
        self.closed.push(Closed {
            index,
            saved,
            local: t.archive.is_some().then(|| Box::new(t)),
        });
    }
    pub fn reopen_closed(&mut self, cx: &mut Cx) {
        self.menu = None;
        while let Some(Closed {
            index,
            saved,
            local,
        }) = self.closed.pop()
        {
            if self.tabs.iter().any(|t| t.seed.id == saved.item.id) {
                continue;
            }
            let boundary = self.tabs.iter().take_while(|t| t.fixed).count();
            let at = if saved.pinned {
                index.min(boundary)
            } else {
                index.clamp(boundary, self.tabs.len())
            };
            if let Some(tab) = local {
                let id = tab.id;
                self.tabs.insert(at, *tab);
                self.activate(id, cx);
            } else {
                if self.registry.get(&saved.item.id.source).is_none() {
                    continue;
                }
                let jump = saved
                    .reading
                    .then(|| self.library.find(&saved.item.id).cloned())
                    .flatten();
                self.open(saved.item, cx);
                if let Some(mut tab) = self.tabs.pop() {
                    tab.fixed = saved.pinned;
                    tab.jump = jump;
                    self.tabs.insert(at, tab);
                }
            }
            self.tab_scroll.scroll_to_item(at);
            self.persist(cx);
            break;
        }
        cx.notify();
    }
    pub fn capture_tabs(&self) -> Vec<SavedTab> {
        self.tabs
            .iter()
            .filter(|t| t.archive.is_none() && !t.session.temporary())
            .take(40)
            .map(|t| SavedTab {
                item: t.seed.clone(),
                pinned: t.fixed,
                reading: t.reading.is_some() || t.reopen || t.jump.is_some(),
            })
            .collect()
    }
    pub fn restore_tabs(&mut self) {
        for item in self.library.collection.tabs.clone() {
            if self.registry.get(&item.item.id.source).is_none()
                || self.tabs.iter().any(|t| t.seed.id == item.item.id)
            {
                continue;
            }
            self.serial += 1;
            self.tabs.push(Tab {
                id: self.serial,
                seed: item.item,
                book: None,
                discovering: false,
                info: None,
                all_credits: false,
                show_closed: false,
                rows: ChapterRows::default(),
                archive: None,
                chapter: 0,
                reading: None,
                page: 0,
                preferred: None,
                jump: None,
                private: false,
                session: Session::Normal,
                denied: None,
                error: None,
                busy: false,
                rev: 0,
                _info_job: None,
                discovery_job: None,
                load: None,
                scroll: UniformListScrollHandle::new(),
                viewport: ScrollHandle::new(),
                y: 0.,
                x: 0.,
                fixed: item.pinned,
                suspended: true,
                reopen: item.reading,
            })
        }
    }
    pub fn resume_tab(&mut self, id: usize, cx: &mut Cx) -> bool {
        let Some(i) = self.tabs.iter().position(|t| t.id == id && t.suspended) else {
            return false;
        };
        let old = self.tabs.remove(i);
        self.open(old.seed, cx);
        if let Some(mut tab) = self.tabs.pop() {
            tab.fixed = old.fixed;
            if old.reopen {
                tab.jump = self.library.find(&tab.seed.id).cloned();
            }
            self.tabs.insert(i, tab)
        }
        self.persist(cx);
        true
    }
    pub(super) fn move_tab(&mut self, from: usize, to: usize, cx: &mut Cx) {
        let Some(a) = self.tabs.iter().position(|t| t.id == from) else {
            return;
        };
        let Some(b) = self.tabs.iter().position(|t| t.id == to) else {
            return;
        };
        if self.tabs[a].fixed == self.tabs[b].fixed {
            let tab = self.tabs.remove(a);
            self.tabs.insert(b, tab);
            self.persist(cx)
        }
    }
    pub(super) fn menu_view(&self, menu: &Menu, size: Size<Pixels>, cx: &mut Cx) -> Stateful<Div> {
        let width = 294.;
        let pos = match menu {
            Menu::Commands => point(px((f32::from(size.width) - width) * 0.5), px(80.)),
            Menu::Versions(_, _, pos)
            | Menu::Home(pos)
            | Menu::Work(_, pos)
            | Menu::Tab(_, pos) => *pos,
        };
        let height: f32 = match menu {
            Menu::Commands | Menu::Home(_) => 430.,
            Menu::Versions(_, anchor, _) => self
                .tab()
                .and_then(|t| {
                    let book = t.book.as_ref()?;
                    let (i, _) = book.locate(anchor)?;
                    let choices = &book.chapters[i].editions;
                    let logins = choices
                        .iter()
                        .filter(|v| t.denied.is_some() || v.translation.access.locked())
                        .count();
                    Some((52. + choices.len() as f32 * 62. + logins as f32 * 36.).min(460.))
                })
                .unwrap_or(235.),
            Menu::Work(_, _) => 288.,
            _ => 235.,
        };
        let height = height.min((f32::from(size.height) - 16.).max(40.));
        let left = f32::from(pos.x).clamp(8., (f32::from(size.width) - width - 8.).max(8.));
        let top = f32::from(pos.y).clamp(8., (f32::from(size.height) - height - 8.).max(8.));
        let mut panel = col()
            .id("context-menu")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .max_h(px(height))
            .overflow_y_scroll()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(RAISED))
            .rounded_xl()
            .shadow_lg()
            .p_2()
            .gap_1()
            .occlude()
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.menu = None;
                cx.notify()
            }));
        if !self.closed.is_empty() && matches!(menu, Menu::Commands | Menu::Tab(..)) {
            panel = panel.child(
                btn(
                    "restore",
                    tr!(
                        "Reopen tab   Ctrl+Shift+T",
                        "Вернуть вкладку   Ctrl+Shift+T"
                    ),
                    false,
                )
                .justify_start()
                .on_click(cx.listener(|s, _, _, cx| s.reopen_closed(cx))),
            );
        }
        match menu {
            Menu::Versions(id, anchor, _) => {
                let Some(t) = self.tab().filter(|t| t.id == *id) else {
                    return panel;
                };
                let Some(book) = &t.book else { return panel };
                let Some((index, _)) = book.locate(anchor) else {
                    return panel;
                };
                let entry = &book.chapters[index];
                panel = panel.child(
                    label(format_ui!(
                        "Chapter {} · Translations",
                        "Глава {} · Переводы",
                        entry.number
                    ))
                    .px_2()
                    .py_1(),
                );
                let mut sites = std::collections::HashSet::new();
                for (j, version) in entry.editions.iter().enumerate() {
                    let site = version.chapter.manga_id.source.clone();
                    let locked = version.translation.access.locked();
                    let chosen = t.preferred.as_ref() == Some(&version.identity());
                    let name = version.team_label().unwrap_or_else(|| {
                        if version.translation.external_id.is_empty() {
                            tr!("Read", "Читать").into()
                        } else {
                            format_ui!("Version {}", "Версия {}", version.translation.external_id)
                        }
                    });
                    let edition = version.clone();
                    let caption = if locked {
                        format!(
                            "{} · {}",
                            source(&site),
                            restriction(
                                version.translation.access.paid(),
                                version.translation.access.opens_at()
                            )
                        )
                    } else {
                        source(&site)
                    };
                    let tip = format!("{name} · {caption}");
                    panel = panel.child(
                        col()
                            .id(("choose-edition", j))
                            .flex_shrink_0()
                            .rounded_lg()
                            .p_2()
                            .cursor_pointer()
                            .when(chosen, |b| b.bg(rgb(0x243450)))
                            .hover(|b| b.bg(rgb(RAISED)))
                            .aria_label(tip.clone())
                            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                            .child(div().truncate().child(if chosen {
                                format!("✓  {name}")
                            } else {
                                name
                            }))
                            .child(label(caption))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.menu = None;
                                if let Some(t) = s.tab()
                                    && let Some((row, col)) =
                                        t.book.as_ref().and_then(|b| b.locate(&edition))
                                {
                                    s.load_chapter(row, Some(col), row == t.chapter, locked, cx);
                                }
                                cx.notify()
                            })),
                    );
                    if (locked || t.denied.is_some()) && sites.insert(site.clone()) {
                        panel = panel.child(
                            btn(
                                ("sign-in-here", j),
                                format_ui!("Sign in · {}", "Войти · {}", source(&site)),
                                false,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.menu = None;
                                    s.login(site.clone(), cx)
                                },
                            )),
                        );
                    }
                }
            }
            Menu::Home(_) => panel = self.home_settings(panel, cx),
            Menu::Commands => {
                panel = panel.child(
                    label(tr!(
                        "Quick access   ·   Ctrl+K",
                        "Быстрый переход   ·   Ctrl K"
                    ))
                    .mx_2()
                    .my_1(),
                );
                for (i, (name, section)) in [
                    (tr!("Home", "Главная"), Section::Home),
                    (tr!("Catalog", "Каталог"), Section::Catalog),
                    (tr!("Library", "Библиотека"), Section::Library),
                    (tr!("New chapters", "Новые главы"), Section::News),
                    (tr!("For you", "Для вас"), Section::Picks),
                    (tr!("History", "История"), Section::History),
                    (tr!("Bookmarks", "Закладки"), Section::Pins),
                    (tr!("Downloads", "Загрузки"), Section::Downloads),
                    (tr!("Sources", "Источники"), Section::Sources),
                ]
                .into_iter()
                .enumerate()
                {
                    panel = panel.child(btn(("cmd", i), name, false).justify_start().on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.menu = None;
                            s.switch(section, cx)
                        }),
                    ))
                }
                panel = panel.child(
                    btn(
                        "open-archive",
                        tr!("Open archive…", "Открыть архив…"),
                        false,
                    )
                    .justify_start()
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.menu = None;
                        s.choose_local(false, cx)
                    })),
                )
            }
            Menu::Tab(id, _) => {
                let id = *id;
                if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                    panel = panel
                        .child(label(t.seed.title.clone()).mx_2())
                        .child(
                            btn(
                                "fix",
                                if t.fixed {
                                    tr!("Unpin", "Открепить")
                                } else {
                                    tr!("Pin", "Закрепить")
                                },
                                false,
                            )
                            .justify_start()
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.menu = None;
                                    if let Some(t) = s.tab_mut(id) {
                                        t.fixed = !t.fixed
                                    }
                                    s.tabs.sort_by_key(|t| !t.fixed);
                                    s.persist(cx)
                                },
                            )),
                        )
                        .child(
                            btn(
                                "close-others",
                                tr!("Close other unpinned tabs", "Закрыть другие незакреплённые"),
                                false,
                            )
                            .justify_start()
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.menu = None;
                                    for i in (0..s.tabs.len()).rev() {
                                        if !s.tabs[i].fixed && s.tabs[i].id != id {
                                            s.remember_closed(i, cx);
                                        }
                                    }
                                    s.activate(id, cx)
                                },
                            )),
                        )
                        .child(
                            btn("close-tab", tr!("Close tab", "Закрыть вкладку"), false)
                                .justify_start()
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.menu = None;
                                    s.close(id, cx)
                                })),
                        );
                }
            }
            Menu::Work(item, _) => {
                let item = item.clone();
                let open = item.clone();
                let sample = item.clone();
                let private = item.clone();
                let dismiss = item.clone();
                let dismissed = self.library.dismissed(&item);
                let watch = item.clone();
                let subscribed = self.library.work(&item.id).is_some_and(|w| w.watch);
                panel = panel
                    .child(label(item.title.clone()).mx_2())
                    .child(
                        btn(
                            "open-work",
                            tr!("Open in background tab", "Открыть в фоновой вкладке"),
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.menu = None;
                            s.open_background(open.clone(), cx)
                        })),
                    )
                    .child(
                        btn(
                            "sample-work",
                            tr!("Try first chapter", "Попробовать"),
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.temporary_tab(sample.clone(), Session::TrialPending, cx)
                        })),
                    )
                    .child(
                        btn(
                            "private-work",
                            tr!("Read privately", "Читать приватно"),
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.temporary_tab(private.clone(), Session::Private, cx)
                        })),
                    )
                    .child(
                        btn("plan-work", tr!("Plan to read", "В планы"), false)
                            .justify_start()
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.menu = None;
                                s.library.work_mut(&item).status =
                                    application::library::Status::Planned;
                                s.rebuild_list();
                                s.persist(cx)
                            })),
                    )
                    .child(
                        btn(
                            "watch-work",
                            if subscribed {
                                tr!("Unfollow", "Перестать следить")
                            } else {
                                tr!("Follow chapters", "Следить за главами")
                            },
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.menu = None;
                            let work = s.library.work_mut(&watch);
                            work.watch = !subscribed;
                            if subscribed {
                                work.set_wait(0);
                            }
                            s.rebuild_list();
                            s.persist(cx)
                        })),
                    )
                    .child(
                        btn(
                            "dismiss-title",
                            if dismissed {
                                tr!("Show again", "Вернуть")
                            } else {
                                tr!("Not interested", "Не интересно")
                            },
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |s, _, _, cx| s.toggle_dismissed(&dismiss, cx))),
                    )
            }
        }
        panel
    }
}

pub(crate) fn make_background(img: &image::RgbaImage) -> (Texture, u32) {
    let small = image::imageops::thumbnail(img, 36, 48);
    let bg = image::imageops::blur(&small, 4.);
    let mut rgb = [0u32; 3];
    for p in small.pixels() {
        for (n, v) in rgb.iter_mut().zip(p.0) {
            *n += v as u32
        }
    }
    let [r, g, b] = rgb.map(|n| 125 + n / (36 * 48 * 2));
    (texture(bg), r << 16 | g << 8 | b)
}
