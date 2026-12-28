use super::*;
use std::{cell::Cell, rc::Rc, time::Duration};

#[derive(Default)]
pub(crate) struct Preview {
    target: Option<Target>,
    serial: usize,
}

struct Target {
    item: SearchResult,
    bounds: Bounds<Pixels>,
    pointer: Pixels,
    visible: bool,
    over_card: bool,
    over_panel: bool,
    close: Option<Task<()>>,
    job: Option<Job>,
    info: Option<MangaInfo>,
}

fn prepare(mut info: MangaInfo) -> MangaInfo {
    info.genres.sort_by_key(|g| !warning_term(&g.name));
    info.tags.sort_by_key(|t| !warning_term(&t.name));
    info.description = info.description.map(|text| {
        text.replace("**", "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    });
    info
}

impl Preview {
    pub(super) fn over_panel(&self) -> bool {
        self.target.as_ref().is_some_and(|t| t.over_panel)
    }

    pub(crate) fn dismiss(&mut self) -> bool {
        self.target.take().is_some_and(|t| t.visible)
    }
}

// Use the whole poster as the anchor. On narrow windows a chart row can span
// most of the viewport, so fall back to the side furthest from the pointer.
fn placement(view: f32, left: f32, right: f32, pointer: f32) -> (f32, f32, bool) {
    let before = left - 22.;
    let after = view - right - 22.;
    if after >= 370. || (after >= before && after >= 260.) {
        (right + 10., after.min(370.), true)
    } else if before >= 260. {
        let width = before.min(370.);
        (left - width - 10., width, false)
    } else {
        let forward = pointer < view / 2.;
        let space = if forward { view - pointer } else { pointer };
        let width = (space - 22.).clamp(0., 370.);
        (
            if forward {
                pointer + 10.
            } else {
                pointer - width - 10.
            },
            width,
            forward,
        )
    }
}

// Include the gutter in the panel hitbox, except when the narrow-window
// fallback positions the panel inside the card next to the pointer.
fn gutter(bounds: Bounds<Pixels>, x: f32, width: f32, forward: bool) -> f32 {
    if forward {
        x - f32::from(bounds.right())
    } else {
        f32::from(bounds.left()) - (x + width)
    }
    .clamp(0., 10.)
}

impl Shell {
    fn update_preview_hover(&mut self, cx: &mut Cx) {
        let Some(t) = self.preview.target.as_mut() else {
            return;
        };
        // GPUI can deliver enter and leave in either order. Keep the dismissal
        // timer independent of the request so crossing never restarts it.
        if t.over_card || t.over_panel {
            t.close = None;
        } else if !t.visible {
            self.preview.dismiss();
        } else if t.close.is_none() {
            t.close = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let _ = weak.update(cx, |s, cx| {
                    if s.preview.dismiss() {
                        cx.notify();
                    }
                });
            }));
        }
    }

    pub(super) fn preview_card(
        &self,
        card: Stateful<Div>,
        item: &SearchResult,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let item = item.clone();
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let slot = bounds.clone();
        card.relative()
            .child(
                canvas(move |b, _, _| slot.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_hover(cx.listener(move |s, over: &bool, w, cx| {
                if let Some(t) = s.preview.target.as_mut()
                    && t.item.id == item.id
                    && (t.bounds == bounds.get()
                        || (!over && !t.bounds.contains(&w.mouse_position())))
                {
                    t.over_card = *over;
                    s.update_preview_hover(cx);
                    return;
                }
                if !over
                    || s.active.is_some()
                    || s.menu.is_some()
                    || s.picker.open
                    || !w.is_window_active()
                {
                    return;
                }
                let redraw = s.preview.dismiss();
                // Dropping the target cancels both the dwell timer and the request.
                let delay = s.run(
                    cx,
                    async { tokio::time::sleep(Duration::from_millis(300)).await },
                    |s, _, cx| s.show_preview(cx),
                );
                s.preview.target = Some(Target {
                    item: item.clone(),
                    bounds: bounds.get(),
                    pointer: w.mouse_position().x,
                    visible: false,
                    over_card: true,
                    over_panel: false,
                    close: None,
                    job: Some(delay),
                    info: None,
                });
                if redraw {
                    cx.notify();
                }
            }))
    }

    fn show_preview(&mut self, cx: &mut Cx) {
        let Some(mut target) = self.preview.target.take() else {
            return;
        };
        let id = &target.item.id;
        target.visible = true;
        target.job = None;
        target.info = self
            .tabs
            .iter()
            .find(|t| &t.seed.id == id)
            .and_then(|t| t.info.clone())
            .map(prepare);
        if target.info.is_none()
            && let Some(site) = self.registry.get(&id.source)
        {
            let slug = id.external_id.clone();
            target.job = Some(self.run(
                cx,
                async move {
                    tokio::time::timeout(Duration::from_secs(8), site.get_info(&slug))
                        .await
                        .ok()?
                        .ok()
                },
                |s, info, _| {
                    if let Some(t) = s.preview.target.as_mut() {
                        t.info = info.map(prepare);
                        t.job = None;
                    }
                },
            ));
        }
        self.preview.serial = self.preview.serial.wrapping_add(1);
        self.preview.target = Some(target);
    }

    pub(super) fn preview_panel(
        &self,
        w: &Window,
        cx: &mut Cx,
    ) -> Option<impl IntoElement + use<>> {
        let t = self.preview.target.as_ref().filter(|t| t.visible)?;
        let item = &t.item;
        let sample = item.clone();
        let size = w.viewport_size();
        let (x, width, forward) = placement(
            size.width.into(),
            t.bounds.left().into(),
            t.bounds.right().into(),
            t.pointer.into(),
        );
        let compact = size.height < px(550.);
        let site = source(&item.id.source);
        let mut panel = col()
            .w(px(width))
            .max_h(size.height - px(54.))
            .overflow_hidden()
            .p(px(16.))
            .gap(px(10.))
            .bg(rgb(0x1c202b))
            .border_1()
            .border_color(rgb(0x414c63))
            .rounded(px(16.))
            .shadow_lg()
            .child(
                row()
                    .child(
                        label(site)
                            .text_color(rgb(0x91bdff))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .when(item.kind.is_some(), |b| {
                        b.child(label(discovery::meta(item)))
                    })
                    .child(div().flex_1())
                    .when_some(item.rating.clone(), |b, r| {
                        b.child(label(format!("★  {r}")).text_color(rgb(0xffda86)))
                    }),
            )
            .child(
                div()
                    .text_ellipsis()
                    .line_clamp(2)
                    .max_h(px(48.))
                    .line_height(px(24.))
                    .text_size(px(19.))
                    .font_weight(FontWeight::BOLD)
                    .child(item.title.clone()),
            )
            .child(
                btn("trial", tr!("Try first chapter", "Попробовать"), true)
                    .h(px(30.))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.temporary_tab(sample.clone(), Session::TrialPending, cx)
                    })),
            );
        if self.section == Section::Catalog
            && let Some(terms) = self.editions.skipped.get(item.id.source.as_str())
        {
            panel = panel.child(
                label(format_ui!(
                    "Skipped · {}",
                    "Не учтено · {}",
                    terms.join(", ")
                ))
                .text_color(rgb(0xf3c28d)),
            );
        }
        if let Some(info) = &t.info {
            let lines = if compact { 4 } else { 6 };
            let description = info
                .description
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(tr!("No description available", "Описание отсутствует"));
            panel = panel.child(
                div()
                    .text_ellipsis()
                    .line_clamp(lines)
                    .max_h(px(20. * lines as f32))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(rgb(0xd8dce7))
                    .child(description.to_owned()),
            );
            if !info.genres.is_empty() || !info.tags.is_empty() {
                panel = panel.child(div().h(px(1.)).bg(rgb(0x333a49)));
            }
            if !info.genres.is_empty() {
                panel = panel.child(terms(
                    w,
                    width,
                    tr!("Genres", "Жанры"),
                    info.genres.iter().map(|g| g.name.as_str()),
                    true,
                    compact,
                ));
            }
            if !info.tags.is_empty() {
                panel = panel.child(terms(
                    w,
                    width,
                    tr!("Tags", "Теги"),
                    info.tags.iter().map(|g| g.name.as_str()),
                    false,
                    compact,
                ));
            }
        } else if t.job.is_some() {
            panel = panel
                .child(
                    col()
                        .gap_2()
                        .children([0.98, 0.94, 0.84, 0.62].map(|fraction| {
                            div()
                                .w(relative(fraction))
                                .h(px(12.))
                                .rounded_md()
                                .bg(rgb(0x303645))
                        })),
                )
                .child(label(tr!("Loading details…", "Загружаем описание…")));
        } else {
            panel = panel.child(label(tr!(
                "Details unavailable",
                "Не удалось загрузить описание"
            )));
        }
        let y = t.bounds.top().max(px(42.));
        let gap = gutter(t.bounds, x, width, forward);
        let serial = self.preview.serial;
        let hitbox = div()
            .id(("preview-area", serial))
            .occlude()
            .when(forward, |b| b.pl(px(gap)))
            .when(!forward, |b| b.pr(px(gap)))
            .on_hover(cx.listener(move |s, over: &bool, _, cx| {
                if s.preview.serial == serial
                    && let Some(t) = s.preview.target.as_mut().filter(|t| t.visible)
                {
                    t.over_panel = *over;
                    s.update_preview_hover(cx);
                }
            }));
        Some(
            anchored()
                .position(point(px(if forward { x - gap } else { x }), y))
                .snap_to_window_with_margin(px(12.))
                .child(hitbox.child(panel.with_animation(
                    ("title-preview", self.preview.serial),
                    Animation::new(Duration::from_millis(160)),
                    move |panel, progress| {
                        let remaining = (1. - progress).powi(3);
                        let shift = if forward { -8. } else { 8. };
                        panel
                            .relative()
                            .left(px(shift * remaining))
                            .opacity(1. - remaining)
                    },
                ))),
        )
    }
}

fn terms<'a>(
    w: &Window,
    width: f32,
    heading: &'static str,
    names: impl ExactSizeIterator<Item = &'a str>,
    genre: bool,
    compact: bool,
) -> Div {
    let (fg, bg) = if genre {
        (0xb7d2ff, 0x293d5c)
    } else {
        (0xd5d9e8, 0x313746)
    };
    let space = width - 34.;
    let mut list = col()
        .gap(px(5.))
        .child(label(heading).font_weight(FontWeight::SEMIBOLD));
    // Leave enough room on the final line for the count of hidden terms.
    let mut names = names.peekable();
    let rows = if compact { 1 } else { 2 };
    for i in 0..rows {
        let mut line = row().gap(px(5.));
        let mut left = space;
        while let Some(name) = names.peek() {
            let warning = warning_term(name);
            let name = name.replace(['\n', '\r'], " ");
            let name: SharedString = if warning { format!("!  {name}") } else { name }.into();
            let measure = w.text_system().shape_line(
                name.clone(),
                px(13.),
                &[w.text_style().to_run(name.len())],
                None,
            );
            let needed = f32::from(measure.width) + 18.;
            let reserve = if i + 1 == rows && names.len() > 1 {
                48.
            } else {
                0.
            };
            if needed + reserve > left && left < space {
                break;
            }
            names.next();
            line = line.child(
                label(name)
                    .text_color(rgb(if warning { WARNING_FG } else { fg }))
                    .bg(rgb(if warning { WARNING_BG } else { bg }))
                    .line_height(px(18.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .max_w(px(space - reserve)),
            );
            left -= needed + 5.;
        }
        if i + 1 == rows && names.len() > 0 {
            line = line.child(label(format!("+{}", names.len())).flex_shrink_0());
        }
        list = list.child(line);
        if names.len() == 0 {
            break;
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::{Bounds, gutter, placement, point, px, size, warning_term};

    #[test]
    fn gutter_connects_both_sides_without_covering_the_card() {
        let card = Bounds::new(point(px(400.), px(10.)), size(px(180.), px(300.)));
        assert_eq!(gutter(card, 590., 370., true), 10.);
        assert_eq!(gutter(card, 20., 370., false), 10.);
        assert_eq!(gutter(card, 500., 280., true), 0.);
        assert_eq!(gutter(card, 210., 280., false), 0.);
    }

    #[test]
    fn warnings_precede_ordinary_terms_without_reordering_them() {
        let mut names = ["Боевик", "Сёнэн", "яОй", "Антигерой", " #Хентай ", "Не яой"];
        names.sort_by_key(|name| !warning_term(name));
        assert_eq!(
            names,
            ["яОй", " #Хентай ", "Боевик", "Сёнэн", "Антигерой", "Не яой"]
        );
        assert!(warning_term("HENTAI") && warning_term("Yaoi"));
        assert!(!warning_term("Не яой") && !warning_term("Романтика"));
    }

    #[test]
    fn places_preview_beside_card() {
        assert_eq!(placement(1100., 20., 190., 80.), (200., 370., true));
        assert_eq!(placement(1100., 910., 1080., 990.), (530., 370., false));
    }

    #[test]
    fn narrow_and_wide_rows_keep_pointer_clear() {
        for (left, right) in [(12., 548.), (190., 370.), (12., 172.), (388., 548.)] {
            for pointer in [left, (left + right) * 0.5, right] {
                let (x, width, _) = placement(560., left, right, pointer);
                assert!(x >= 12. && x + width <= 548. && width >= 258.);
                assert!(pointer < x || pointer > x + width);
            }
        }
    }
}
