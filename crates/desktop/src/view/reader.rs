use super::*;
use application::library::ReaderOptions;
use std::time::{Duration, Instant};

pub(crate) struct Controls {
    pub menu: bool,
    pub options: ReaderOptions,
    pub shortcuts: Option<usize>,
    pub scroll: f32,
    pub hiding: bool,
    pub at_edge: bool,
    pub last: Instant,
    pub seeking: bool,
    pub previous: Option<(usize, f32, f32)>,
    pub scrolled: Option<Instant>,
    pub hovering: Option<usize>,
    pub sample: Option<(usize, Texture)>,
    pub preview: Option<Job>,
    pub position: ScrollHandle,
    pub reader_area: ScrollHandle,
    pub prefetch: Option<Job>,
    pub next: Option<(Edition, Reading, PageSource)>,
    pub save_timer: Option<Task<()>>,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            menu: false,
            options: Default::default(),
            shortcuts: None,
            scroll: 0.,
            hiding: false,
            at_edge: false,
            last: Instant::now(),
            seeking: false,
            previous: None,
            scrolled: None,
            hovering: None,
            sample: None,
            preview: None,
            position: ScrollHandle::new(),
            reader_area: ScrollHandle::new(),
            prefetch: None,
            next: None,
            save_timer: None,
        }
    }
}
impl Controls {
    // Visibility and the auto-hide timer belong to the reading session.
    pub(crate) fn reset_chapter(&mut self) {
        self.previous = None;
        self.seeking = false;
        self.scrolled = None;
        self.prefetch = None;
        self.next = None;
        self.menu = false;
        self.shortcuts = None;
        self.scroll = 0.;
    }
}
impl Shell {
    pub fn reader_options(&mut self) {
        let stored = self
            .tab()
            .and_then(|t| self.library.work(&t.seed.id))
            .and_then(|w| w.reader.clone());
        if let Some(opts) = stored {
            self.library.zoom = opts.zoom;
            self.library.native_size = opts.native;
            self.library.continuous = opts.continuous;
            self.controls.options = opts;
        } else {
            self.controls.options = ReaderOptions {
                zoom: self.library.zoom,
                continuous: self.library.continuous,
                native: self.library.native_size,
                ..Default::default()
            };
        }
    }
    pub fn save_options(&mut self, cx: &mut Cx) {
        if let Some(seed) = self
            .tab()
            .filter(|t| t.archive.is_none() && !t.session.temporary())
            .map(|t| t.seed.clone())
        {
            let opts = &mut self.controls.options;
            opts.zoom = self.library.zoom;
            opts.native = self.library.native_size;
            opts.continuous = self.library.continuous;
            self.library.work_mut(&seed).reader = Some(opts.clone());
            self.persist(cx)
        }
    }
    pub fn spread(&self, available: f32) -> bool {
        !self.library.continuous
            && self.controls.options.double
            && available >= 740.
            && self.library.zoom == 0
            && !self.library.native_size
    }
    pub fn page_gap(&self) -> f32 {
        self.controls.options.gap.min(32) as f32
    }
    pub fn toggle_mode(&mut self, cx: &mut Cx) {
        self.library.continuous = !self.library.continuous;
        self.controls.scroll = 0.;
        self.auto = None;
        self.scroll_by(0., 0., cx);
        self.save_options(cx);
        self.prefetch_chapter(cx)
    }
    pub fn immersive(&self) -> bool {
        (self.controls.options.auto_hide || self.controls.hiding)
            && self
                .tab()
                .is_some_and(|t| t.reading.is_some() && t.error.is_none())
    }
    pub fn conceal(&self) -> bool {
        self.immersive()
            && self.controls.hiding
            && !self.controls.seeking
            && !self.controls.menu
            && self.menu.is_none()
    }
    pub fn pointer(&mut self, pos: Point<Pixels>, size: Size<Pixels>, cx: &mut Cx) {
        if !self.immersive() {
            return;
        }
        let (x, y, w, h) = (
            f32::from(pos.x),
            f32::from(pos.y),
            f32::from(size.width),
            f32::from(size.height),
        );
        let on_panel = !self.conceal()
            && (y <= 135.
                || y >= h - 24.
                || (self.sidebar
                    && w >= 800.
                    && x < 275.
                    && self.tab().is_some_and(|t| t.archive.is_none())));
        let edge = on_panel || x.min(w - x).min(y.min(h - y)) <= 18.;
        if edge {
            self.wake(cx)
        } else if self.controls.at_edge {
            self.controls.last = Instant::now();
        }
        self.controls.at_edge = edge;
    }
    pub fn wake(&mut self, cx: &mut Cx) {
        self.controls.last = Instant::now();
        if self.controls.hiding {
            self.controls.hiding = false;
            cx.notify()
        }
    }
    pub fn start_hide_timer(&self, cx: &mut Cx) {
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(450))
                    .await;
                if weak
                    .update(cx, |s, cx| {
                        if s.controls
                            .scrolled
                            .is_some_and(|at| at.elapsed() > Duration::from_millis(650))
                        {
                            s.controls.scrolled = None;
                            cx.notify()
                        }
                        if !s.controls.hiding
                            && !s.controls.seeking
                            && s.immersive()
                            && !s.controls.at_edge
                            && s.menu.is_none()
                            && !s.controls.menu
                            && s.controls.last.elapsed() > Duration::from_millis(900)
                        {
                            s.controls.hiding = true;
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach()
    }
    pub fn save_offset(&mut self, cx: &mut Cx) {
        if self.controls.save_timer.is_some() {
            return;
        }
        self.controls.save_timer = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = weak.update(cx, |s, cx| {
                s.controls.save_timer = None;
                if let Some(t) = s.tab()
                    && t.reading.is_some()
                    && s.pages.contains_key(&t.page)
                {
                    s.record(false, cx)
                }
            });
        }));
    }
    pub fn reader_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        if self.tab().is_none_or(|t| t.reading.is_none()) {
            return false;
        }
        if let Some(i) = self.controls.shortcuts.take() {
            if key != "escape"
                && ![
                    "f11", "up", "down", "left", "right", "space", "pageup", "pagedown",
                ]
                .contains(&key)
            {
                let keys = &mut self.library.collection.keys;
                if let Some(j) = keys.iter().position(|k| k == key) {
                    keys.swap(i, j)
                } else {
                    keys[i] = key.to_owned()
                }
                self.persist(cx);
            }
            cx.notify();
            return true;
        }
        match key {
            "escape" if self.controls.seeking => {
                self.controls.seeking = false;
                self.cancel_sample();
                self.wake(cx);
                cx.notify()
            }
            "escape" if self.controls.menu => {
                self.controls.menu = false;
                self.wake(cx);
                cx.notify()
            }
            "escape" if self.conceal() => self.wake(cx),
            "escape" if w.is_fullscreen() => {
                w.toggle_fullscreen();
                self.wake(cx)
            }
            "f11" => {
                w.toggle_fullscreen();
                self.wake(cx)
            }
            _ => match self.library.collection.keys.iter().position(|k| k == key) {
                Some(0) => self.pin(cx),
                Some(1) => self.toggle_mode(cx),
                Some(2) => {
                    self.controls.menu = !self.controls.menu;
                    self.wake(cx);
                    cx.notify()
                }
                Some(3) => {
                    self.sidebar = !self.sidebar;
                    cx.notify()
                }
                _ => return false,
            },
        }
        true
    }

    pub(super) fn reader_menu(
        &self,
        t: &Tab,
        scale: String,
        tip: String,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let opts = &self.controls.options;
        let native = self.library.native_size && self.library.zoom == 0;
        let mut panel =
            col()
                .id("reader-menu")
                .absolute()
                .top(px(if self.immersive() { 132. } else { 4. }))
                .bottom(px(if self.immersive() { 22. } else { 4. }))
                .right_1()
                .w(px(294.))
                .p_3()
                .overflow_y_scroll()
                .bg(rgb(PANEL))
                .rounded_xl()
                .shadow_lg()
                .gap_3()
                .occlude()
                .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.controls.menu = false;
                    s.controls.shortcuts = None;
                    s.wake(cx);
                    cx.notify()
                }))
                .child(
                    row()
                        .justify_between()
                        .child(
                            label(tr!("Reader", "Чтение"))
                                .text_color(rgb(TXT))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(btn("done", tr!("Hide  ×", "Скрыть  ×"), false).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.controls.menu = false;
                                s.controls.shortcuts = None;
                                cx.notify()
                            }),
                        )),
                )
                .child(
                    row()
                        .gap_1()
                        .child(
                            btn("zoom-out", "−", false)
                                .aria_label(tr!("Zoom out", "Уменьшить"))
                                .tooltip(|w, cx| {
                                    Tooltip::new(tr!("Zoom out · Ctrl −", "Уменьшить · Ctrl −"))
                                        .build(w, cx)
                                })
                                .on_click(cx.listener(|s, _, _, cx| s.zoom(-1, cx))),
                        )
                        .child(
                            btn("reset", scale, !native)
                                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                                .on_click(cx.listener(|s, _, _, cx| s.zoom(0, cx))),
                        )
                        .child(
                            btn("zoom-in", "+", false)
                                .aria_label(tr!("Zoom in", "Увеличить"))
                                .tooltip(|w, cx| {
                                    Tooltip::new(tr!("Zoom in · Ctrl +", "Увеличить · Ctrl +"))
                                        .build(w, cx)
                                })
                                .on_click(cx.listener(|s, _, _, cx| s.zoom(1, cx))),
                        )
                        .child(
                            btn("native", "1:1", native)
                                .on_click(cx.listener(|s, _, _, cx| s.native_zoom(cx))),
                        ),
                )
                .child(
                    row()
                        .gap_1()
                        .child(
                            btn(
                                "single",
                                tr!("Page", "Страница"),
                                !self.library.continuous && !opts.double,
                            )
                            .px_2()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.controls.options.double = false;
                                if s.library.continuous {
                                    s.toggle_mode(cx)
                                } else {
                                    s.save_options(cx)
                                }
                            })),
                        )
                        .child(
                            btn(
                                "double",
                                tr!("Spread", "Разворот"),
                                !self.library.continuous && opts.double,
                            )
                            .px_2()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.controls.options.double = true;
                                s.library.zoom = 0;
                                s.library.native_size = false;
                                if s.library.continuous {
                                    s.toggle_mode(cx)
                                } else {
                                    s.save_options(cx)
                                }
                            })),
                        )
                        .child(
                            btn("strip", tr!("Continuous", "Лента"), self.library.continuous)
                                .px_2()
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if !s.library.continuous {
                                        s.toggle_mode(cx)
                                    }
                                })),
                        ),
                )
                .when(!self.library.continuous && opts.double, |b| {
                    b.child(label(tr!(
                        "Right to left · 740 px and up · Auto",
                        "Справа налево · от 740 px · Авто"
                    )))
                })
                .child(
                    row()
                        .flex_wrap()
                        .child(
                            btn(
                                "page-gap",
                                format_ui!("Gap {} px", "Зазор {} px", self.page_gap()),
                                false,
                            )
                            .bg(rgb(RAISED))
                            .on_click(cx.listener(|s, _, _, cx| {
                                let o = &mut s.controls.options;
                                o.gap = match o.gap {
                                    0 => 8,
                                    8 => 16,
                                    16 => 32,
                                    _ => 0,
                                };
                                s.save_options(cx)
                            })),
                        )
                        .child(
                            btn(
                                "speed",
                                format_ui!("Speed {}%", "Скорость {}%", opts.speed),
                                false,
                            )
                            .bg(rgb(RAISED))
                            .on_click(cx.listener(|s, _, _, cx| {
                                let o = &mut s.controls.options;
                                o.speed = match o.speed {
                                    100 => 150,
                                    150 => 200,
                                    200 => 50,
                                    _ => 100,
                                };
                                s.save_options(cx)
                            })),
                        )
                        .child(
                            btn("smooth", tr!("Smooth", "Плавно"), opts.smooth).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.controls.options.smooth = !s.controls.options.smooth;
                                    s.save_options(cx)
                                }),
                            ),
                        )
                        .child(
                            btn(
                                "night",
                                match opts.night {
                                    1 => tr!("Night · soft", "Ночь · мягко"),
                                    2 => tr!("Night · darker", "Ночь · темнее"),
                                    _ => tr!("Night filter", "Ночной фильтр"),
                                },
                                opts.night > 0,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                let night = &mut s.controls.options.night;
                                *night = match *night {
                                    0 => 1,
                                    1 => 2,
                                    _ => 0,
                                };
                                s.save_options(cx);
                                cx.notify()
                            })),
                        )
                        .child(
                            btn(
                                "hide-chrome",
                                tr!("Auto-hide", "Автоскрытие"),
                                opts.auto_hide,
                            )
                            .tooltip(|w, cx| {
                                Tooltip::new(tr!(
                                    "Move the pointer to the edge to show controls",
                                    "Подведите мышь к краю, чтобы вернуть панели"
                                ))
                                .build(w, cx)
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.controls.options.auto_hide = !s.controls.options.auto_hide;
                                s.controls.at_edge = false;
                                s.wake(cx);
                                cx.notify();
                                s.save_options(cx)
                            })),
                        )
                        .child(
                            btn(
                                "fullscreen",
                                tr!("Full screen   F11", "На весь экран   F11"),
                                false,
                            )
                            .bg(rgb(RAISED))
                            .on_click(cx.listener(|s, _, w, cx| {
                                w.toggle_fullscreen();
                                s.controls.menu = false;
                                s.wake(cx);
                                cx.notify()
                            })),
                        ),
                )
                .child(label(tr!("Translation", "Перевод")).flex_shrink_0());
        if let (Some(book), Some(reading)) = (&t.book, &t.reading) {
            for (i, version) in book.chapters[t.chapter].choices() {
                let index = t.chapter;
                let locked = version.translation.access.locked();
                let text = if locked {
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
                let tip = text.clone();
                panel = panel.child(
                    btn(("edition", i), text, reading.edition == i)
                        .max_w_full()
                        .overflow_hidden()
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.load_chapter(index, Some(i), true, locked, cx)
                        })),
                );
            }
        }
        panel = panel.child(label(tr!("Keyboard shortcuts", "Горячие клавиши")).flex_shrink_0());
        for (i, name) in [
            tr!("Bookmark", "Закладка"),
            tr!("Continuous / pages", "Лента / страницы"),
            tr!("Settings", "Настройки"),
            tr!("Chapter list", "Список глав"),
        ]
        .into_iter()
        .enumerate()
        {
            let key = if self.controls.shortcuts == Some(i) {
                tr!("Press a key…", "Нажмите…").to_string()
            } else {
                self.library.collection.keys[i].to_uppercase()
            };
            panel = panel.child(
                row()
                    .justify_between()
                    .flex_shrink_0()
                    .child(label(name))
                    .child(
                        btn(("key", i), key, false)
                            .bg(rgb(RAISED))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                w.focus(&s.focus, cx);
                                s.controls.shortcuts = Some(i);
                                cx.notify()
                            })),
                    ),
            );
        }
        panel
    }

    pub fn prefetch_chapter(&mut self, cx: &mut Cx) {
        if !self.library.continuous
            || self.controls.prefetch.is_some()
            || self.controls.next.is_some()
        {
            return;
        }
        let Some(t) = self.tab() else { return };
        if t.private
            || t.session.temporary()
            || t.discovering
            || t.reading
                .as_ref()
                .is_none_or(|r| t.page + 3 < r.pages.len())
        {
            return;
        }
        let Some(book) = t.book.clone() else { return };
        let Some(index) = t.adjacent(1) else { return };
        if !book.chapters.get(index).is_some_and(Entry::accessible) {
            return;
        }
        let preferred = t.preferred.clone();
        let registry = self.registry.clone();
        let engine = self.images.clone();
        self.controls.prefetch = Some(self.run(
            cx,
            async move {
                let entry = &book.chapters[index];
                let r = resolve(&registry, entry, preferred.as_ref(), None)
                    .await
                    .ok()?;
                let file = engine
                    .page_source(&r.pages[0].image_url, r.referer, Priority::Neighbor)
                    .await
                    .ok()?;
                Some((entry.editions[r.edition].clone(), r, file))
            },
            |s, next, _| s.controls.next = next,
        ));
    }
    pub fn use_prefetch(&mut self, index: usize, cx: &mut Cx) -> bool {
        let Some((edition, _, _)) = &self.controls.next else {
            return false;
        };
        let Some((row, col)) = self.tab().and_then(|t| t.book.as_ref()?.locate(edition)) else {
            return false;
        };
        if row != index {
            return false;
        }
        let (_, mut r, file) = self.controls.next.take().unwrap();
        r.edition = col;
        self.clear_chapter();
        let t = self.tab_mut(self.active.unwrap()).unwrap();
        t.chapter = index;
        t.reading = Some(r);
        t.page = 0;
        t.y = 0.;
        t.x = 0.;
        t.error = None;
        t.denied = None;
        t.private = false;
        self.after_open(cx);
        self.originals.insert(0, file);
        self.show_page(cx);
        true
    }
    pub fn wheel_zoom(&mut self, d: i32, pos: Point<Pixels>, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        let b = t.viewport.bounds();
        let available = f32::from(b.size.width);
        let dx = f32::from(pos.x - b.origin.x) - available / 2.;
        let dy = f32::from(pos.y - b.origin.y);
        let before = self.page_width(t.page, available);
        if before <= 0. {
            return;
        }
        let (x, y) = (t.x + dx / before, t.y + dy / before);
        self.library.zoom = (self.library.zoom + d).clamp(-6, 12);
        let t = self.tab().unwrap();
        let width = self.page_width(t.page, available);
        let t = self.tab_mut(t.id).unwrap();
        t.x = x - dx / width;
        t.y = y - dy / width;
        self.scroll_by(0., 0., cx);
        self.save_options(cx)
    }
    pub fn wheel(&mut self, dy: f32, dx: f32, cx: &mut Cx) {
        let dy = dy * self.controls.options.speed.clamp(50, 200) as f32 / 100.;
        if !self.controls.options.smooth || dx != 0. {
            self.scroll_by(dy, dx, cx);
            return;
        }
        if dy.signum() != self.controls.scroll.signum() {
            self.controls.scroll = 0.
        }
        self.controls.scroll = (self.controls.scroll + dy).clamp(-1800., 1800.);
        cx.notify()
    }
    pub fn cancel_sample(&mut self) {
        self.controls.hovering = None;
        self.controls.preview = None;
        if let Some((_, image)) = self.controls.sample.take() {
            self.trash.push(image.image)
        }
    }
    pub(super) fn toggle_tools(&mut self, cx: &mut Cx) {
        if self.conceal() {
            self.wake(cx)
        } else {
            self.controls.menu = false;
            self.controls.hiding = true;
            self.cancel_sample();
        }
        cx.notify();
    }
    pub(super) fn move_seek(&mut self, x: Pixels, cx: &mut Cx) {
        if self.controls.seeking
            && let Some(n) = self
                .tab()
                .and_then(|t| t.reading.as_ref())
                .map(|r| r.pages.len())
        {
            self.preview_at(self.progress_index(x, n), cx)
        }
    }
    fn finish_seek(&mut self, x: Pixels, cx: &mut Cx) {
        if !std::mem::take(&mut self.controls.seeking) {
            return;
        }
        self.cancel_sample();
        self.wake(cx);
        cx.notify();
        let Some(t) = self.tab() else { return };
        let Some(r) = &t.reading else { return };
        let i = self.progress_index(x, r.pages.len());
        if i == t.page || t.busy {
            return;
        }
        if i.abs_diff(t.page) >= 3 {
            self.controls.previous = Some((t.page, t.x, t.y));
        }
        self.jump_page(i, 0., 0., cx)
    }
    fn jump_page(&mut self, i: usize, x: f32, y: f32, cx: &mut Cx) {
        self.controls.scroll = 0.;
        self.auto = None;
        if let Some(t) = self.active.and_then(|id| self.tab_mut(id))
            && t.reading.as_ref().is_some_and(|r| i < r.pages.len())
        {
            t.page = i;
            t.x = x;
            t.y = y;
            self.show_page(cx)
        }
    }
    pub(super) fn jump_back(&self, previous: usize, compact: bool, cx: &mut Cx) -> Stateful<Div> {
        btn(
            "undo-seek",
            if compact {
                format!("↶  {}", previous + 1)
            } else {
                format_ui!("↶  Return · p. {}", "↶  Вернуться · стр. {}", previous + 1)
            },
            false,
        )
        .when(compact, |b| b.px_1())
        .aria_label(format_ui!(
            "Return to page {}",
            "Вернуться на страницу {}",
            previous + 1
        ))
        .tooltip(move |w, cx| {
            Tooltip::new(format_ui!(
                "Return to page {}",
                "Вернуться на страницу {}",
                previous + 1
            ))
            .build(w, cx)
        })
        .bg(rgb(RAISED))
        .on_click(cx.listener(|s, _, _, cx| {
            cx.stop_propagation();
            if let Some((i, x, y)) = s.controls.previous.take() {
                s.jump_page(i, x, y, cx)
            }
        }))
    }
    pub(super) fn chapter_end(&self, t: &Tab, book: &Book, cx: &mut Cx) -> Div {
        let index = t.chapter;
        let id = t.id;
        let mut line = row()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .justify_center()
            .bg(rgb(PANEL))
            .py_1()
            .gap_1();
        if let Some(next_index) = t.adjacent(1) {
            let next = &book.chapters[next_index];
            line = line.child(
                btn(
                    "next-chapter",
                    if next.accessible() {
                        format_ui!("Next · Chapter {}  →", "Дальше · Глава {}  →", next.number)
                    } else {
                        format_ui!(
                            "Chapter {} · {}",
                            "Глава {} · {}",
                            next.number,
                            closed_note(next)
                        )
                    },
                    true,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(idx) = s.tab().filter(|t| t.id == id).and_then(|t| t.adjacent(1)) {
                        s.read(idx, None, false, cx)
                    }
                })),
            );
        } else if t.session.temporary() {
            line = line.child(
                btn(
                    "keep-at-end",
                    if t.session == Session::Private {
                        tr!("Save progress", "Вести историю")
                    } else {
                        tr!("Keep reading", "Продолжить читать")
                    },
                    true,
                )
                .on_click(cx.listener(|s, _, _, cx| s.keep_reading(cx))),
            );
        } else {
            let watch = self.library.work(&t.seed.id).is_some_and(|w| w.watch);
            line = line
                .child(
                    btn(
                        "notify-next",
                        if watch {
                            tr!("✓  Following", "✓  Слежу")
                        } else {
                            tr!("Notify me of new chapters", "Уведомить о продолжении")
                        },
                        !watch,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.change_work(id, cx, |w| {
                            w.watch = !watch;
                            if watch {
                                w.set_wait(0);
                            }
                            w.fresh.clear()
                        })
                    })),
                )
                .child(
                    btn(
                        "read-others",
                        tr!("Back to reading list", "К начатым"),
                        false,
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.switch(Section::History, cx))),
                );
        }
        if let Some(entry) = book.chapters.get(index)
            && entry.editions.len() > 1
        {
            let anchor = entry.editions[0].clone();
            line = line.child(
                btn("swap-version", tr!("Translation", "Перевод"), false).on_click(cx.listener(
                    move |s, e: &ClickEvent, _, cx| {
                        s.menu = Some(tabs::Menu::Versions(
                            id,
                            Box::new(anchor.clone()),
                            e.position(),
                        ));
                        cx.notify()
                    },
                )),
            )
        }
        line
    }
    fn preview_at(&mut self, i: usize, cx: &mut Cx) {
        if self.controls.hovering == Some(i) {
            return;
        }
        self.cancel_sample();
        let Some(t) = self.tab() else { return };
        let Some(r) = &t.reading else { return };
        let Some(p) = r.pages.get(i) else { return };
        let url = p.image_url.clone();
        let archive = t.archive.clone();
        let referer = r.referer;
        let priority = if t.private || t.session.temporary() {
            Priority::Account
        } else {
            Priority::Cover
        };
        self.controls.hovering = Some(i);
        let delay = if self.controls.seeking { 80 } else { 190 };
        let engine = self.images.clone();
        self.controls.preview = Some(self.run(
            cx,
            async move {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                if let Some(archive) = archive {
                    let file = tokio::task::spawn_blocking(move || {
                        PageSource::local(archive.read(i).ok()?).ok()
                    })
                    .await
                    .ok()??;
                    return engine
                        .decode_page(file, |img| {
                            texture(image::imageops::thumbnail(&img, 144, 198))
                        })
                        .await
                        .ok();
                }
                engine
                    .load_with(&url, referer, 144, priority, texture)
                    .await
                    .ok()
                    .flatten()
            },
            move |s, img, _| s.controls.sample = img.map(|v| (i, v)),
        ));
        cx.notify()
    }
    fn progress_index(&self, x: Pixels, n: usize) -> usize {
        let b = self.controls.position.bounds();
        ((f32::from(x - b.origin.x) / f32::from(b.size.width).max(1.) * n as f32).max(0.) as usize)
            .min(n.saturating_sub(1))
    }
    // Show completion without losing the top strip used to resume reading.
    pub(super) fn progress_page(&self, t: &Tab) -> usize {
        if let Some(r) = &t.reading
            && self.strip_finished(t)
        {
            r.pages.len().saturating_sub(1)
        } else {
            t.page
        }
    }

    pub(super) fn progress(&self, t: &Tab, n: usize, cx: &mut Cx) -> Stateful<Div> {
        row()
            .id("position")
            .track_scroll(&self.controls.position)
            .h(px(18.))
            .w_full()
            .flex_shrink_0()
            .cursor_pointer()
            .aria_label(tr!("Go to page", "Перейти на страницу"))
            .child(
                div()
                    .rounded_full()
                    .h(px(4.))
                    .bg(rgb(RAISED))
                    .w_full()
                    .child(
                        div().rounded_full().bg(rgb(ACCENT)).h_full().w(relative(
                            (self
                                .controls
                                .hovering
                                .filter(|_| self.controls.seeking)
                                .unwrap_or_else(|| self.progress_page(t))
                                + 1) as f32
                                / n.max(1) as f32,
                        )),
                    ),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                s.preview_at(s.progress_index(e.position.x, n), cx)
            }))
            .on_hover(cx.listener(|s, over: &bool, _, cx| {
                if !over && !s.controls.seeking {
                    s.cancel_sample();
                    cx.notify()
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.controls.seeking = true;
                    s.controls.scroll = 0.;
                    s.auto = None;
                    s.preview_at(s.progress_index(e.position.x, n), cx);
                    cx.notify()
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| s.finish_seek(e.position.x, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| s.finish_seek(e.position.x, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::Controls;
    #[test]
    fn changing_chapter_clears_transient_controls_but_keeps_visibility() {
        for (auto, hidden) in [(false, true), (true, true), (false, false), (true, false)] {
            let mut controls = Controls {
                hiding: hidden,
                menu: true,
                seeking: true,
                scroll: 120.,
                previous: Some((3, 0., 0.)),
                ..Default::default()
            };
            controls.options.auto_hide = auto;
            let last = controls.last;
            controls.reset_chapter();
            assert_eq!(controls.hiding, hidden);
            assert_eq!(controls.options.auto_hide, auto);
            assert_eq!(controls.last, last);
            assert!(!controls.menu && !controls.seeking && controls.previous.is_none());
            assert_eq!(controls.scroll, 0.);
        }
    }
}
