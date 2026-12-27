use super::*;
use application::catalog::{Facet, FacetFilter, FacetKind};
use application::reader::normalized;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Category {
    #[default]
    All,
    Genres,
    Tags,
    Selected,
    Settings,
}

#[derive(Default)]
pub(crate) struct Picker {
    pub open: bool,
    pub expanded: [Option<usize>; 2],
    pub flexible: bool,
    draft_flexible: bool,
    support: HashMap<(FacetKind, String), String>,
    pub applied: Vec<FacetFilter>,
    draft: Vec<FacetFilter>,
    terms: Vec<(Facet, String)>,
    category: Category,
    visible: Vec<usize>,
    cursor: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl Picker {
    pub(super) fn similar_facets(&self, details: &MangaInfo) -> Vec<Facet> {
        let mut result = Vec::new();
        let wanted = |kind, name: &str| {
            let key = normalized(name).replace(' ', "");
            if matches!(
                key.as_str(),
                "18" | "18+"
                    | "веб"
                    | "вцвете"
                    | "ггмужчина"
                    | "ггженщина"
                    | "16"
                    | "16+"
                    | ""
            ) {
                return None;
            }
            self.terms
                .iter()
                .find(|(f, k)| f.kind == kind && key == *k)
                .map(|(f, _)| f.clone())
                .or_else(|| {
                    self.terms.is_empty().then(|| Facet {
                        kind,
                        name: name.into(),
                    })
                })
        };
        result.extend(
            details
                .tags
                .iter()
                .find_map(|tag| wanted(FacetKind::Tag, &tag.name)),
        );
        result.extend(
            details
                .genres
                .iter()
                .find_map(|genre| wanted(FacetKind::Genre, &genre.name)),
        );
        if result.is_empty() {
            result.extend(
                details
                    .tags
                    .iter()
                    .filter(|t| !t.name.chars().any(|c| c.is_ascii_digit()))
                    .take(1)
                    .map(|t| Facet {
                        kind: FacetKind::Tag,
                        name: t.name.clone(),
                    }),
            );
        }
        result
    }
    pub fn ready(&self) -> bool {
        !self.terms.is_empty()
    }

    pub fn install(&mut self, terms: Vec<Facet>, text: &str) {
        self.terms = terms
            .into_iter()
            .map(|t| {
                let key = normalized(&t.name).replace(' ', "");
                (t, key)
            })
            .collect();
        self.terms
            .sort_by(|(a, k), (b, l)| (a.kind, k).cmp(&(b.kind, l)));
        self.terms.dedup_by(|(a, _), (b, _)| a == b);
        self.filter(text);
    }
    fn filter(&mut self, text: &str) {
        let key = normalized(text).replace(' ', "");
        let mut matches: Vec<_> = self
            .terms
            .iter()
            .enumerate()
            .filter_map(|(i, (t, name))| {
                let valid = match self.category {
                    Category::Genres => t.kind == FacetKind::Genre,
                    Category::Tags => t.kind == FacetKind::Tag,
                    Category::Selected => self.draft.iter().any(|f| f.facet == *t),
                    Category::All => true,
                    Category::Settings => false,
                };
                if !valid {
                    return None;
                }
                let pos = name.find(&key)?;
                Some((!key.is_empty() && *name != key, pos, i))
            })
            .collect();
        matches.sort_unstable();
        self.visible = matches.into_iter().map(|(_, _, i)| i).collect();
        self.cursor = (!key.is_empty() && !self.visible.is_empty()).then_some(0);
        self.scroll = UniformListScrollHandle::new();
    }
    fn toggle(&mut self, row: usize, text: &str) {
        if let Some(&i) = self.visible.get(row) {
            self.terms[i].0.cycle(&mut self.draft);
            if self.category == Category::Selected {
                self.filter(text);
            }
        }
    }
}

impl Shell {
    pub fn load_terms(&mut self, cx: &mut Cx) {
        if self.tag_job.is_some() || self.picker.ready() {
            return;
        }
        let registry = self.registry.clone();
        self.tag_job = Some(self.run(
            cx,
            async move { application::timeline::terms(&registry).await },
            |s, terms, cx| {
                s.tag_job = None;
                s.picker.support = terms
                    .iter()
                    .map(|(f, ids)| {
                        (
                            (f.kind, f.name.clone()),
                            ids.iter()
                                .map(|id| source(&SourceId::new(id.clone())))
                                .collect::<Vec<_>>()
                                .join(" · "),
                        )
                    })
                    .collect();
                s.picker.install(
                    terms.into_iter().map(|(f, _)| f).collect(),
                    &s.term_input.read(cx).value(),
                );
            },
        ));
    }
    pub fn watch_picker(&mut self, cx: &mut Cx) {
        cx.subscribe(&self.term_input, |s, _, event: &InputEvent, cx| {
            if !s.picker.open {
                return;
            }
            let text = s.term_input.read(cx).value();
            match event {
                InputEvent::Change => s.picker.filter(&text),
                InputEvent::PressEnter { .. } => {
                    if let Some(row) = s.picker.cursor {
                        s.picker.toggle(row, &text);
                    } else if text.is_empty() {
                        s.apply_filters(cx);
                    }
                }
                _ => return,
            }
            cx.notify()
        })
        .detach();
    }

    fn apply_filters(&mut self, cx: &mut Cx) {
        self.picker.flexible = self.picker.draft_flexible;
        self.picker.applied.clone_from(&self.picker.draft);
        let title = self.input.read(cx).value().to_string();
        if self.section == Section::Catalog {
            self.search_current(title, 1, cx);
        } else {
            self.search(title, 1, cx);
        }
    }

    pub(super) fn open_preferences(&mut self, w: &mut Window, cx: &mut Cx) {
        self.open_picker(w, cx);
        self.switch_category(Category::Settings, w, cx)
    }
    pub(super) fn open_picker(&mut self, w: &mut Window, cx: &mut Cx) {
        self.menu = None;
        self.picker.open = true;
        self.picker.draft_flexible = self.picker.flexible;
        self.picker.draft.clone_from(&self.picker.applied);
        self.picker.category = Category::All;
        self.term_input.update(cx, |v, cx| v.set_value("", w, cx));
        self.picker.filter("");
        self.load_terms(cx);
        w.focus(&self.term_input.focus_handle(cx), cx);
        cx.notify();
    }
    fn dismiss_picker(&mut self, w: &mut Window, cx: &mut Cx) {
        self.picker.open = false;
        w.focus(&self.focus, cx);
        cx.notify()
    }
    fn switch_category(&mut self, category: Category, w: &mut Window, cx: &mut Cx) {
        self.picker.category = category;
        self.term_input.update(cx, |v, cx| v.set_value("", w, cx));
        self.picker.filter("");
        if category == Category::Settings {
            w.focus(&self.focus, cx)
        } else {
            w.focus(&self.term_input.focus_handle(cx), cx)
        }
        cx.notify()
    }
    fn picker_row(&self, row_index: usize, cx: &mut Cx) -> Stateful<Div> {
        let (term, _) = &self.picker.terms[self.picker.visible[row_index]];
        let state = self
            .picker
            .draft
            .iter()
            .find(|f| f.facet == *term)
            .map(|f| f.excluded);
        let (symbol, color, hint) = match state {
            None => ("", MUTED, tr!("Include", "Включить")),
            Some(false) => ("✓", 0x79aaff, tr!("Exclude", "Исключить")),
            Some(true) => ("−", 0xff988b, tr!("Clear selection", "Снять выбор")),
        };
        let name = term.name.clone();
        let kind = i18n::metadata(term.kind.label());
        let sites = self
            .picker
            .support
            .get(&(term.kind, name.clone()))
            .cloned()
            .unwrap_or_default();
        let tip = format!("{name} · {sites} · {hint}");
        row()
            .id(("facet", row_index))
            .w_full()
            .h(px(48.))
            .px_2()
            .rounded_md()
            .aria_label(format!("{kind} {name} · {sites} · {hint}"))
            .cursor_pointer()
            .when(self.picker.cursor == Some(row_index), |r| {
                r.bg(rgb(0x263049))
            })
            .hover(|r| r.bg(rgb(RAISED)))
            .active(|r| r.bg(rgb(0x344263)))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .child(
                row()
                    .size(px(18.))
                    .flex_shrink_0()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(rgb(if state.is_some() { color } else { 0x666c7b }))
                    .justify_center()
                    .when(state.is_some(), |b| b.bg(rgb(color)))
                    .text_color(rgb(BG))
                    .font_weight(FontWeight::BOLD)
                    .child(symbol),
            )
            .child(
                col()
                    .flex_1()
                    .justify_center()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .when(state.is_some(), |d| d.text_color(rgb(color)))
                            .child(name),
                    )
                    .child(label(sites).text_size(px(12.))),
            )
            .child(label(kind))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.picker.toggle(row_index, &s.term_input.read(cx).value());
                w.focus(&s.term_input.focus_handle(cx), cx);
                cx.notify()
            }))
    }

    pub(super) fn picker_overlay(&self, size: Size<Pixels>, cx: &mut Cx) -> Div {
        let width = f32::from(size.width);
        let height = f32::from(size.height);
        let top =
            90. + if width < 966. { 40. } else { 0. } + if self.tabs.is_empty() { 0. } else { 48. };
        // The narrow header puts the search controls on their own row.
        let right = if width < 966. {
            20.
        } else {
            100. + (width - 966.) * 0.5
        };
        let n = self.picker.draft.len();
        let mut categories = row().gap_1().flex_shrink_0();
        for (i, (category, name)) in [
            (Category::All, tr!("All", "Все").to_string()),
            (Category::Genres, tr!("Genres", "Жанры").into()),
            (Category::Tags, tr!("Tags", "Теги").into()),
            (
                Category::Selected,
                format_ui!("Selected · {n}", "Выбрано · {n}"),
            ),
            (Category::Settings, tr!("More", "Ещё").into()),
        ]
        .into_iter()
        .enumerate()
        {
            categories = categories.child(
                btn(("category", i), name, self.picker.category == category)
                    .px_2()
                    .on_click(cx.listener(move |s, _, w, cx| s.switch_category(category, w, cx))),
            );
        }
        let mut panel = col()
            .absolute()
            .top(px(top))
            .right(px(right))
            .w(px(458.))
            .h(px((height - top - 42.).clamp(222., 508.)))
            .p_3()
            .gap_2()
            .rounded_xl()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(0x383e4a))
            .shadow_lg()
            .occlude()
            .child(categories);
        if self.picker.category == Category::Settings {
            panel = panel
                .child(
                    col()
                        .id("filter-prefs")
                        .flex_1()
                        .overflow_y_scroll()
                        .child(self.filter_settings(cx)),
                )
                .child(
                    btn("done-prefs", tr!("Done", "Готово"), false)
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, w, cx| s.dismiss_picker(w, cx))),
                );
        } else {
            panel = panel
                .child(div().flex_shrink_0().child(Input::new(&self.term_input)))
                .child(
                    row()
                        .flex_shrink_0()
                        .gap_2()
                        .child(
                            btn(
                                "strict",
                                tr!("Strict", "Строгий"),
                                !self.picker.draft_flexible,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.picker.draft_flexible = false;
                                cx.notify()
                            })),
                        )
                        .child(
                            btn(
                                "flexible",
                                tr!("Flexible", "Гибкий"),
                                self.picker.draft_flexible,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.picker.draft_flexible = true;
                                cx.notify()
                            })),
                        )
                        .child(label(if self.picker.draft_flexible {
                            tr!("Any genre · supported tags", "Любой жанр · доступные теги")
                        } else {
                            tr!("Match all filters", "Все условия обязательны")
                        })),
                )
                .child(
                    label(tr!(
                        "Click once to include, twice to exclude, three times to clear",
                        "1 клик — включить · 2 — исключить · 3 — снять выбор"
                    ))
                    .flex_shrink_0(),
                );
            let count = self.picker.visible.len();
            if count == 0 {
                let empty = if self.tag_job.is_some() {
                    tr!("Loading genres and tags…", "Загружаем жанры и теги…")
                } else if !self.picker.ready() {
                    tr!("Couldn’t load the list", "Не удалось загрузить список")
                } else if self.picker.category == Category::Selected && n == 0 {
                    tr!("Nothing selected yet", "Вы пока ничего не выбрали")
                } else {
                    tr!("No matches", "Совпадений нет")
                };
                panel = panel.child(
                    col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .child(label(empty))
                        .when(self.tag_job.is_none() && !self.picker.ready(), |b| {
                            b.child(
                                btn("retry-facets", tr!("Retry", "Повторить"), false)
                                    .on_click(cx.listener(|s, _, _, cx| s.load_terms(cx))),
                            )
                        }),
                );
            } else {
                panel = panel.child(
                    uniform_list(
                        "facet-rows",
                        count,
                        cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter(|&i| i < s.picker.visible.len())
                                .map(|i| s.picker_row(i, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.picker.scroll)
                    .w_full()
                    .flex_1()
                    .min_h_0(),
                );
            }
            panel = panel.child(
                row()
                    .flex_shrink_0()
                    .justify_between()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(RAISED))
                    .child(
                        btn("reset-facets", tr!("Reset", "Сбросить"), false).on_click(cx.listener(
                            |s, _, w, cx| {
                                s.picker.draft.clear();
                                s.picker.draft_flexible = false;
                                s.switch_category(Category::All, w, cx)
                            },
                        )),
                    )
                    .child(
                        row()
                            .child(
                                btn("cancel-facets", tr!("Cancel", "Отмена"), false)
                                    .on_click(cx.listener(|s, _, w, cx| s.dismiss_picker(w, cx))),
                            )
                            .child(
                                btn("apply-facets", tr!("Apply", "Применить"), true).on_click(
                                    cx.listener(|s, _, w, cx| {
                                        w.focus(&s.focus, cx);
                                        s.apply_filters(cx);
                                    }),
                                ),
                            ),
                    ),
            );
        }
        div()
            .absolute()
            .inset_0()
            .child(div().absolute().inset_0().occlude().on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.dismiss_picker(w, cx);
                    cx.stop_propagation();
                }),
            ))
            .child(panel)
    }
    pub(super) fn picker_keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        if !self.picker.open {
            return;
        }
        let key = e.keystroke.key.as_str();
        let count = self.picker.visible.len();
        match key {
            "escape" => self.dismiss_picker(w, cx),
            "enter" if e.keystroke.modifiers.control => {
                w.focus(&self.focus, cx);
                self.apply_filters(cx)
            }
            "up" | "down" if count > 0 => {
                let i = match self.picker.cursor {
                    None => 0,
                    Some(i) if key == "up" => i.saturating_sub(1),
                    Some(i) => (i + 1).min(count - 1),
                };
                self.picker.cursor = Some(i);
                self.picker.scroll.scroll_to_item(i, ScrollStrategy::Center);
                cx.notify()
            }
            _ => return,
        }
        cx.stop_propagation();
    }
    pub(super) fn active_filters(&self, cx: &mut Cx) -> Stateful<Div> {
        let mut bar = row()
            .id("active-filters")
            .overflow_x_scroll()
            .flex_shrink_0()
            .gap_1();
        if self.picker.flexible {
            bar = bar.child(
                btn("strict-again", tr!("Flexible  ×", "Гибкий  ×"), true).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.picker.flexible = false;
                        s.search_current(s.query.clone(), 1, cx);
                    },
                )),
            );
        }
        for (i, item) in self.picker.applied.iter().enumerate() {
            let name = format!(
                "{} · {}{}  ×",
                i18n::metadata(item.facet.kind.label()),
                if item.excluded { "− " } else { "" },
                item.facet.name
            );
            bar = bar.child(
                btn(("remove-facet", i), name, false)
                    .bg(rgb(RAISED))
                    .text_color(rgb(if item.excluded { 0xff988b } else { 0xb7d2ff }))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.picker.applied.remove(i);
                        s.search_current(s.query.clone(), 1, cx);
                    })),
            );
        }
        if self.picker.applied.len() > 1 {
            bar = bar.child(
                btn("clear-facets", tr!("Clear all", "Сбросить все"), false).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.picker.applied.clear();
                        s.picker.flexible = false;
                        s.search_current(s.query.clone(), 1, cx);
                    },
                )),
            );
        }
        bar
    }
}

#[cfg(test)]
mod tests {
    use super::{Category, Facet, FacetKind::*, Picker};
    #[test]
    fn search_keeps_hidden_selections_and_distinguishes_kinds() {
        let mut picker = Picker::default();
        picker.install(
            [
                (Tag, "ГГ имба"),
                (Tag, "Магия"),
                (Genre, "Магия"),
                (Genre, "Боевик"),
            ]
            .into_iter()
            .map(|(kind, name)| Facet {
                kind,
                name: name.into(),
            })
            .collect(),
            "гг  ИМБ",
        );
        assert_eq!(picker.visible.len(), 1);
        picker.filter("ггимба");
        assert_eq!(picker.visible.len(), 1);
        picker.toggle(0, "ггимба");
        picker.filter("боевик");
        picker.toggle(0, "боевик");
        assert_eq!(picker.draft.len(), 2);
        picker.filter("магия");
        assert_eq!(picker.visible.len(), 2);
        picker.category = Category::Selected;
        picker.filter("");
        assert_eq!(picker.visible.len(), 2);
        picker.toggle(0, "");
        assert!(picker.draft[1].excluded);
        picker.toggle(0, "");
        assert_eq!(picker.visible.len(), 1);
        assert!(picker.applied.is_empty());
    }
}
