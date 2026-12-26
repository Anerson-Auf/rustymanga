use super::*;
use application::{
    catalog::Query,
    library::picks::{Block, Preferences},
};

pub(crate) struct Feed {
    pub enabled: bool,
    pub detail: Option<Block>,
    pub editing: bool,
    rows: Vec<(Block, Vec<SearchResult>)>,
    external: Vec<(Block, SearchResult)>,
    failed: bool,
}
impl Default for Feed {
    fn default() -> Self {
        Self {
            enabled: true,
            detail: None,
            editing: false,
            rows: vec![],
            external: vec![],
            failed: false,
        }
    }
}
impl Feed {
    pub fn overview(&self) -> bool {
        self.enabled && self.detail.is_none()
    }
    pub fn resume(&self) -> bool {
        self.enabled && self.detail == Some(Block::Resume)
    }
    pub fn heading(&self) -> &'static str {
        self.detail
            .filter(|_| self.enabled)
            .map_or(tr!("For you", "Для вас"), |b| {
                i18n::metadata(b.label())
            })
    }
    pub fn build(&mut self, lib: &Library, detail: &mut Vec<SearchResult>) {
        self.rows.clear();
        detail.clear();
        let prefs = &lib.collection.picks;
        if let Some(b) = self.detail {
            *detail = lib.picks_for(b, &self.external);
        } else if !self.editing {
            for b in prefs.blocks().into_iter().filter(|b| prefs.visible(*b)) {
                let mut entries = lib.picks_for(b, &self.external);
                if !entries.is_empty() {
                    entries.truncate(6);
                    self.rows.push((b, entries));
                }
            }
        }
    }
    pub fn visible_cards(&self) -> Vec<SearchResult> {
        self.rows
            .iter()
            .flat_map(|(_, items)| items.iter().cloned())
            .collect()
    }
}
impl Shell {
    pub fn request_feed(&mut self, cx: &mut Cx) {
        let picks = &self.library.collection.picks;
        let mut queries = vec![];
        if picks.visible(Block::Similar)
            && let Some(tag) = self.library.pick_tag(1)
        {
            queries.push((
                Block::Similar,
                SourceId::new("mangalib"),
                Query {
                    include: vec![tag.into()],
                    ..Default::default()
                },
            ));
        }
        for (site, credit) in &picks.following {
            let block = Preferences::credit_block(credit);
            if picks.visible(block) {
                queries.push((
                    block,
                    site.clone(),
                    Query {
                        credit: Some((site.clone(), credit.clone())),
                        ..Default::default()
                    },
                ));
            }
        }
        self.books.personal.external.clear();
        self.books.personal.failed = false;
        if queries.is_empty() {
            return;
        }
        let registry = self.registry.clone();
        let filters = self.library.filters.clone();
        self.books.pick_job = Some(self.run(
            cx,
            async move {
                let mut rows = Vec::new();
                let mut failed = false;
                for (block, id, q) in queries {
                    let Some(site) = registry.get(&id) else {
                        continue;
                    };
                    let mut filters = filters.clone();
                    filters.sort = if block == Block::Similar {
                        Sort::Rating
                    } else {
                        Sort::Newest
                    };
                    match q.fetch(site.as_ref(), &filters, 1).await {
                        Ok(page) => rows.extend(page.results.into_iter().map(|item| (block, item))),
                        Err(_) => failed = true,
                    }
                }
                (rows, failed)
            },
            |s, (rows, failed), cx| {
                s.books.pick_job = None;
                s.books.personal.external = rows;
                s.books.personal.failed = failed;
                if s.section == Section::Picks && s.books.personal.enabled {
                    s.rebuild_list();
                    if s.active.is_none() {
                        s.refresh_covers(cx);
                    }
                }
            },
        ));
    }

    fn edit_feed(&self, cx: &mut Cx) -> Div {
        let prefs = &self.library.collection.picks;
        let blocks = prefs.blocks();
        let mut panel = col().gap_1().max_w(px(620.)).child(label(tr!(
            "Reorder sections · hidden sections won’t load",
            "Порядок разделов · скрытые разделы не загружаются"
        )));
        for (i, &block) in blocks.iter().enumerate() {
            let shown = prefs.visible(block);
            let mut line = row()
                .bg(rgb(PANEL))
                .rounded_lg()
                .flex_shrink_0()
                .p_1()
                .child(
                    btn(
                        ("visible", i),
                        if shown {
                            tr!("✓ Visible", "✓ Показан")
                        } else {
                            tr!("Hidden", "Скрыт")
                        },
                        shown,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.library.collection.picks.toggle(block);
                        s.persist(cx)
                    })),
                )
                .child(
                    div()
                        .truncate()
                        .flex_1()
                        .child(i18n::metadata(block.label())),
                );
            for (step, cap, hint) in [
                (-1isize, "↑", tr!("Move section up", "Поднять раздел")),
                (1, "↓", tr!("Move section down", "Опустить раздел")),
            ] {
                if i.checked_add_signed(step).is_some_and(|j| j < blocks.len()) {
                    line = line.child(
                        btn(("shift", i * 2 + usize::from(step > 0)), cap, false)
                            .aria_label(hint)
                            .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.library.collection.picks.shift(block, step);
                                s.persist(cx)
                            })),
                    );
                }
            }
            panel = panel.child(line);
        }
        panel = panel.child(
            label(tr!(
                "To follow an author or team, open their list of works.",
                "Чтобы добавить автора или команду, откройте список их работ."
            ))
            .mt_2(),
        );
        for (i, (site, c)) in prefs.following.iter().enumerate() {
            let (site, c) = (site.clone(), c.clone());
            panel = panel.child(
                row()
                    .flex_shrink_0()
                    .child(
                        label(format!(
                            "{} · {} · {}",
                            c.name,
                            i18n::metadata(c.role.label()),
                            source(&site)
                        ))
                        .flex_1(),
                    )
                    .child(
                        btn(("unfollow", i), tr!("Remove", "Убрать"), false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.library.collection.picks.follow(site.clone(), c.clone());
                                s.persist(cx)
                            },
                        )),
                    ),
            );
        }
        panel
    }

    pub(super) fn personal_feed(&self, width: f32, cx: &mut Cx) -> Stateful<Div> {
        let feed = &self.books.personal;
        let mut content = col().id("personal").overflow_y_scroll().flex_1().gap_4();
        if feed.editing {
            return content.child(self.edit_feed(cx));
        }
        let n = (((width - 40.) / 157.).floor() as usize).clamp(3, 6);
        let card = ((width - 56. - 12. * (n - 1) as f32) / n as f32)
            .min(180.)
            .floor();
        for (index, (block, items)) in feed.rows.iter().enumerate() {
            let b = *block;
            let title = row()
                .justify_between()
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(i18n::metadata(b.label())),
                )
                .child(
                    btn(("show-all", index), tr!("All →", "Все →"), false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.books.personal.detail = Some(b);
                            s.offset = 0;
                            s.rebuild_list();
                            s.refresh_covers(cx);
                            cx.notify()
                        },
                    )),
                );
            let mut strip = row().gap_3().items_start();
            for (i, item) in items.iter().take(n).enumerate() {
                let mark = self.library.find(&item.id);
                let note = match b {
                    Block::Resume | Block::Later => mark
                        .map(|m| {
                            format_ui!("Ch. {} · p. {}", "Гл. {} · стр. {}", m.number, m.page + 1)
                        })
                        .unwrap_or_default(),
                    Block::Stock => self
                        .library
                        .work(&item.id)
                        .map(|w| format_ui!("Unread · {}", "В запасе · {}", w.unread))
                        .unwrap_or_default(),
                    Block::New => self
                        .library
                        .work(&item.id)
                        .map(|w| format_ui!("New chapters · {}", "Новых глав · {}", w.fresh.len()))
                        .unwrap_or_default(),
                    _ => discovery::meta(item),
                };
                let pin = mark.filter(|_| b == Block::Resume).cloned();
                let seed = item.clone();
                let tip = seed.title.clone();
                strip = strip.child(
                    col()
                        .w(px(card))
                        .gap_1()
                        .flex_shrink_0()
                        .id(("personal-item", index * 6 + i))
                        .cursor_pointer()
                        .hover(|v| v.text_color(rgb(ACCENT)))
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .child(self.cover(item, card, card * 1.38))
                        .child(label(note))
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
                            if let Some(m) = pin.clone() {
                                s.open_pin(m, cx)
                            } else {
                                s.open(seed.clone(), cx)
                            }
                        })),
                );
            }
            content = content.child(col().gap_2().flex_shrink_0().child(title).child(strip));
        }
        if self.books.pick_job.is_some() {
            let mut skeleton = row().gap_3().flex_shrink_0();
            for _ in 0..n {
                skeleton = skeleton.child(
                    div()
                        .rounded_lg()
                        .bg(rgb(PANEL))
                        .w(px(card))
                        .h(px(card * 1.38)),
                );
            }
            content = content.child(skeleton);
        } else if feed.rows.is_empty() {
            content = content.child(
                col()
                    .gap_2()
                    .items_start()
                    .child(label(tr!(
                        "Your reading history and works by favorite authors will appear here.",
                        "Здесь появятся книги из истории и работы любимых авторов."
                    )))
                    .child(
                        btn("find-books", tr!("Open catalog", "Открыть каталог"), true)
                            .on_click(cx.listener(|s, _, _, cx| s.switch(Section::Catalog, cx))),
                    ),
            );
        }
        if feed.failed {
            content = content.child(
                row()
                    .child(label(tr!(
                        "Some shelves couldn’t load",
                        "Часть подборок не загрузилась"
                    )))
                    .child(
                        btn("retry-picks", tr!("Retry", "Повторить"), false).on_click(cx.listener(
                            |s, _, _, cx| {
                                s.request_picks(cx);
                                cx.notify()
                            },
                        )),
                    ),
            );
        }
        content
    }
}
