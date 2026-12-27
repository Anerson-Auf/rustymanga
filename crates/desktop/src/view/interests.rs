use super::*;
use application::library::interests::{Affinity, InterestBatch, Interests};

#[derive(Default)]
pub(crate) struct State {
    pub(crate) profile: Interests,
    batch: InterestBatch,
    job: Option<Job>,
    expanded: bool,
}
impl State {
    pub(super) fn loading(&self) -> bool {
        self.job.is_some()
    }
}

impl Shell {
    pub(super) fn score_bar(&self, t: &Tab, cx: &mut Cx) -> Div {
        let score = self.library.work(&t.seed.id).and_then(|w| w.score());
        let id = t.id;
        let mut bar = row().gap_1().flex_wrap().child(
            label(score.map_or_else(
                || tr!("My score", "Моя оценка").to_owned(),
                |n| format_ui!("My score  {n}/10", "Моя оценка  {n}/10"),
            ))
            .w(px(118.))
            .flex_shrink_0()
            .when(score.is_some(), |b| b.text_color(rgb(0xffda86)))
            .mr_1(),
        );
        for first in [1u8, 6] {
            let mut half = row().gap_1().flex_shrink_0();
            for n in first..first + 5 {
                let active = score == Some(n);
                let caption = format_ui!("Rate {n} out of 10", "Оценить на {n} из 10");
                half = half.child(
                    button(
                        ("score", n as usize),
                        n.to_string(),
                        active,
                        if active { 0xffdf98 } else { 0x3e4961 },
                    )
                    .aria_label(caption)
                    .px_0()
                    .w(px(28.))
                    .h(px(28.))
                    .rounded(px(9.))
                    .bg(rgb(if active { 0xffd17c } else { RAISED }))
                    .text_color(rgb(if active { 0x201807 } else { TXT }))
                    .on_click(cx.listener(move |s, _, _, cx| s.rate_title(id, Some(n), cx))),
                );
            }
            bar = bar.child(half);
        }
        if score.is_some() {
            bar = bar.child(
                btn("clear-score", tr!("Remove", "Снять"), false)
                    .h(px(28.))
                    .px_2()
                    .text_color(rgb(MUTED))
                    .on_click(cx.listener(move |s, _, _, cx| s.rate_title(id, None, cx))),
            );
        }
        bar
    }

    fn rate_title(&mut self, id: usize, score: Option<u8>, cx: &mut Cx) {
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let work = self.library.work_mut(&t.seed);
        if work.score() == score {
            return;
        }
        if let Some(info) = t.info.as_ref() {
            let genres = info
                .genres
                .iter()
                .map(|g| g.name.clone())
                .collect::<Vec<_>>();
            let tags = info.tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
            work.rate(score, &genres, &tags);
        } else {
            work.rate(score, &[], &[]);
        }
        self.ratings_changed(cx);
    }

    pub(crate) fn ratings_changed(&mut self, cx: &mut Cx) {
        self.persist(cx);
        self.queue_account_sync(cx);
        if self.section == Section::Interests {
            self.request_interests(cx);
            self.rebuild_interests();
            if self.active.is_none() {
                self.refresh_covers(cx);
            }
        }
    }

    pub(crate) fn request_interests(&mut self, cx: &mut Cx) {
        self.offset = 0;
        let profile = self.library.interests();
        let mut state = State {
            profile,
            ..Default::default()
        };
        if state.profile.can_suggest() {
            let library = self.library.clone();
            let registry = self.registry.clone();
            state.job = Some(self.run(
                cx,
                async move { library.interest_candidates(&registry).await },
                |s, batch, cx| {
                    s.books.interests.job = None;
                    if s.section != Section::Interests {
                        return;
                    }
                    s.books.interests.batch = batch;
                    s.rebuild_interests();
                    if s.active.is_none() {
                        s.refresh_covers(cx);
                    }
                },
            ));
        }
        self.books.interests = state;
    }

    pub(crate) fn rebuild_interests(&mut self) {
        self.books.rows = self
            .books
            .interests
            .batch
            .items
            .iter()
            .filter(|s| self.books.matches(&s.item.title) && self.library.unread_interest(&s.item))
            .map(|s| s.item.clone())
            .collect();
        if self.offset >= self.books.rows.len() {
            self.offset = 0;
        }
    }

    pub(super) fn interest_reason(&self, item: &SearchResult) -> String {
        self.books
            .interests
            .batch
            .items
            .iter()
            .find(|s| s.item.id == item.id)
            .map(|s| {
                s.reasons
                    .iter()
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .unwrap_or_default()
    }

    pub(super) fn interests_status(&self, cx: &mut Cx) -> Div {
        let state = &self.books.interests;
        let p = &state.profile;
        let mut bar = row();
        if p.rated > 0 {
            bar = bar.child(
                label(format_ui!(
                    "Rated  {}    ·    ★ {:.1}",
                    "Оценок  {}    ·    ★ {:.1}",
                    p.rated,
                    p.average
                ))
                .text_color(rgb(0xffda86)),
            );
        }
        if state.loading() {
            bar = bar.child(label(tr!("Finding titles…", "Подбираем…")));
        } else if p.can_suggest() {
            bar = bar.child(
                btn("refresh-interests", tr!("Refresh", "Обновить"), false)
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| s.switch(Section::Interests, cx))),
            );
        }
        bar
    }

    pub(super) fn interests_empty(&self) -> &'static str {
        let state = &self.books.interests;
        if state.profile.rated == 0 {
            tr!(
                "Rate a title on its page to get started.",
                "Поставьте оценку в карточке манги, чтобы начать."
            )
        } else if state.profile.tags.is_empty() && state.profile.genres.is_empty() {
            tr!(
                "Open a rated title to load genres and tags.",
                "Откройте оценённую мангу, чтобы загрузить жанры и теги."
            )
        } else if !state.profile.can_suggest() {
            tr!(
                "Rate more titles 8 or higher for suggestions.",
                "Оцените больше тайтлов на 8 или выше для подбора."
            )
        } else if state.batch.failed {
            tr!(
                "Some sources are unavailable. Try refreshing.",
                "Часть источников недоступна. Попробуйте обновить."
            )
        } else {
            tr!("No new matches yet.", "Пока нет новых совпадений.")
        }
    }

    pub(super) fn interests_header(&self, width: f32, cx: &mut Cx) -> Div {
        let state = &self.books.interests;
        let p = &state.profile;
        let mut block = col().w_full().gap_3().flex_shrink_0();
        if p.genres.is_empty() && p.tags.is_empty() {
            return block.child(col().p_4().gap_2().rounded_xl().bg(rgb(PANEL))
                .child(discovery::heading(tr!("Find your next read", "Что почитать дальше")))
                .child(div().text_color(rgb(MUTED)).child(tr!(
                    "Scores of 8–10 guide recommendations. Titles you have started stay out of this list.",
                    "По оценкам от 8 подберём мангу с похожими жанрами и тегами. Уже начатое сюда не попадёт."))));
        }
        let expand = p.genres.len().max(p.tags.len()) > 3;
        let mut groups = if width < 520. {
            col()
        } else {
            row().items_start()
        };
        for (heading, terms, accent) in [
            (tr!("Genres", "Жанры"), &p.genres, 0x98c1ff),
            (tr!("Tags", "Теги"), &p.tags, 0xc3b3ff),
        ] {
            if !terms.is_empty() {
                groups = groups.child(
                    affinities(heading, terms, accent, state.expanded)
                        .when(width >= 520., |b| b.flex_1()),
                );
            }
        }
        block = block.child(groups.gap_2()).child(
            row()
                .justify_between()
                .flex_wrap()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr!("Based on your scores", "По вашим оценкам")),
                )
                .when(state.batch.failed && !self.books.rows.is_empty(), |b| {
                    b.child(label(tr!(
                        "Some sources are unavailable",
                        "Часть источников недоступна"
                    )))
                })
                .when(expand, |b| {
                    b.child(
                        btn(
                            "more-interests",
                            if state.expanded {
                                tr!("Collapse", "Свернуть")
                            } else {
                                tr!("All interests", "Все интересы")
                            },
                            false,
                        )
                        .text_color(rgb(0x9ec5ff))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.books.interests.expanded = !s.books.interests.expanded;
                            cx.notify();
                        })),
                    )
                }),
        );
        block
    }
}

fn affinities(title: &'static str, terms: &[Affinity], accent: u32, expanded: bool) -> Div {
    let mut list = col().bg(rgb(PANEL)).rounded_xl().p_3().gap_2().child(
        row()
            .justify_between()
            .child(
                div()
                    .text_color(rgb(accent))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(label(tr!(
                "Rated    ·    Average",
                "Оценок    ·    Средняя"
            ))),
    );
    for term in terms.iter().take(if expanded { terms.len() } else { 3 }) {
        let warning = warning_term(&term.name);
        list = list.child(
            row()
                .child(
                    label(if warning {
                        format!("!  {}", term.name)
                    } else {
                        term.name.clone()
                    })
                    .flex_1()
                    .text_size(px(14.))
                    .text_color(rgb(if warning { WARNING_FG } else { TXT })),
                )
                .child(label(term.count.to_string()).w(px(26.)).text_right())
                .child(
                    div()
                        .w(px(42.))
                        .h(px(4.))
                        .bg(rgb(0x353841))
                        .rounded_full()
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(relative(term.average / 10.))
                                .bg(rgb(accent)),
                        ),
                )
                .child(
                    label(format!("{:.1}", term.average))
                        .w(px(32.))
                        .text_right()
                        .text_color(rgb(TXT)),
                ),
        );
    }
    list
}
