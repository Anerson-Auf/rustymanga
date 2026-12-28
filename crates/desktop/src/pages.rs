use super::*;
use std::time::{Duration, Instant};

// A single printed page can consist of many strips, including 4px seams.
// Bound the number of requests even for malformed or extremely small images.
const MAX_STRIPS: usize = 32;

// Include the first unknown strip. Its file header will trigger a new layout.
fn strip_ahead(mut top: f32, viewport: f32, height: impl Fn(usize) -> Option<f32>) -> usize {
    for offset in 0..MAX_STRIPS {
        let Some(h) = height(offset) else {
            return offset;
        };
        top += h;
        if top >= viewport * 1.5 {
            return offset;
        }
    }
    MAX_STRIPS - 1
}

fn decode_order(
    page: usize,
    ahead: usize,
    mut remaining: u64,
    dimensions: impl Fn(usize) -> Option<(u32, u32)>,
) -> Vec<usize> {
    let mut selected = Vec::with_capacity(4);
    let required = page..=page + ahead;
    for i in required.clone().chain(
        [Some(page + 1), page.checked_sub(1), Some(page + 2)]
            .into_iter()
            .flatten()
            .filter(|i| !required.contains(i)),
    ) {
        let Some((w, h)) = dimensions(i) else {
            if i == page {
                break;
            }
            continue;
        };
        let pixels = u64::from(w) * u64::from(h);
        if required.contains(&i) || pixels <= remaining {
            selected.push(i);
            remaining = remaining.saturating_sub(pixels);
        }
    }
    selected
}

fn display_width(available: f32, original: u32, dpi: f32, native: bool, zoom: i32) -> f32 {
    let pixels = original as f32;
    let base = if native {
        pixels
    } else {
        pixels.min(available.min(920.) * dpi)
    };
    (base * (1. + zoom.clamp(-6, 12) as f32 * 0.1)).round() / dpi
}

// Scroll input only moves the reading position. A short last strip can
// already be fully visible while the top of the viewport is several files back.
fn strip_bottom(
    heights: impl Iterator<Item = Option<f32>>,
    gap: f32,
    viewport: f32,
) -> Option<f32> {
    let mut heights = heights;
    let first = heights.next()??;
    let total = heights.try_fold(first, |sum, h| Some(sum + gap + h?))?;
    Some((total - viewport).max(0.))
}

fn forward_step(dy: f32, offset: f32, bottom: Option<f32>) -> (f32, bool) {
    match bottom {
        Some(end) if offset + dy >= end => ((end - offset).max(0.), true),
        _ => (dy, false),
    }
}

// Logical pixels per second. Cap elapsed time after stalls so resuming
// rendering cannot skip a panel. Only pointer displacement sets the speed.
fn auto_step(distance: f32, elapsed: Duration) -> f32 {
    let d = (distance.abs() - 8.).max(0.);
    let speed = (d * (9. + 0.065 * d)).min(16000.);
    distance.signum() * speed * elapsed.as_secs_f32().min(0.040)
}

#[cfg(test)]
mod tests {
    use super::{Duration, display_width, forward_step, strip_ahead, strip_bottom};

    #[test]
    fn middle_scroll_follows_displacement_independent_of_refresh_rate() {
        let step = |d| super::auto_step(d, Duration::from_millis(10));
        assert_eq!(step(-8.), 0.);
        assert_eq!(step(0.), 0.);
        assert_eq!(step(250.), -step(-250.));
        assert!(step(200.) > 2. * step(100.));
        assert!(step(430.) > step(320.));
        assert_eq!(
            step(250.) * 2.,
            super::auto_step(250., Duration::from_millis(20))
        );
        assert!(super::auto_step(1600., Duration::from_secs(2)) <= 640.);
    }
    #[test]
    fn strip_stops_with_the_last_panel_still_in_view() {
        // Four normal strips followed by the 4px seam at the end of chapter 10.1.
        let heights = [341., 341., 341., 341., 4.].map(|h| Some(h * 920. / 1440.));
        let end = strip_bottom(heights.into_iter(), 0., 823.).unwrap();
        assert!((end - 51.).abs() < 0.01);
        assert_eq!(forward_step(440., 0., Some(end)), (end, true));
        for dy in [0.01, 78., 440., 640., 1800.] {
            assert_eq!(forward_step(dy, end, Some(end)), (0., true));
        }
    }

    #[test]
    fn strip_handles_missing_images_and_short_or_tall_final_pages() {
        let bottom = |a: &[Option<f32>]| strip_bottom(a.iter().copied(), 8., 800.);
        assert_eq!(bottom(&[Some(800.), None]), None);
        assert_eq!(bottom(&[Some(400.), Some(400.)]), Some(8.));
        assert_eq!(bottom(&[Some(4.)]), Some(0.));
        assert_eq!(bottom(&[Some(1200.)]), Some(400.));
        assert_eq!(forward_step(78., 100., Some(400.)), (78., false));
        assert_eq!(forward_step(90., 380., Some(400.)), (20., true));
        assert_eq!(forward_step(90., 450., Some(400.)), (0., true));
        assert_eq!(forward_step(90., 450., None), (90., false));
    }
    fn decode_order(page: usize, dimensions: impl Fn(usize) -> Option<(u32, u32)>) -> Vec<usize> {
        super::decode_order(page, 0, 16_000_000, dimensions)
    }
    #[test]
    fn strip_prepares_visible_pages_before_the_anchor_changes() {
        let dimensions = |_| Some((800, 11500));
        for budget in [8_000_000, 16_000_000] {
            for (remaining, ahead) in [(2400., 0), (1000., 1), (333., 1)] {
                let needed = strip_ahead(remaining - 11500., 863., |_| Some(11500.));
                assert_eq!(needed, ahead);
                let order = super::decode_order(11, needed, budget, dimensions);
                assert_eq!(order, if ahead == 0 { vec![11] } else { vec![11, 12] });
            }
        }
        let needed = strip_ahead(-300., 900., |i| (i < 2).then_some(500.));
        assert_eq!(needed, 2);
        assert_eq!(strip_ahead(-300., 900., |i| (i == 0).then_some(500.)), 1);
        assert_eq!(
            super::decode_order(11, 1, 8_000_000, |i| (i == 11).then_some((800, 11500))),
            [11]
        );
    }

    #[test]
    fn strip_fills_the_screen_after_click_scroll_and_resize() {
        // ReManga chapter 550261, from page 54. Every seventh file is a seam.
        let dimensions = |i: usize| Some((1440, if i % 7 == 0 { 4 } else { 341 }));
        for (width, viewport, scrolled) in [
            (920., 863., 0.),
            (920., 863., 126.),
            (920., 1035., 126.),
            (368., 1035., 60.),
        ] {
            let height = |i| dimensions(53 + i).map(|(w, h)| width * h as f32 / w as f32);
            let ahead = strip_ahead(-scrolled, viewport, height);
            assert!(ahead > 2);
            let covered = (0..=ahead).map(|i| height(i).unwrap()).sum::<f32>() - scrolled;
            assert!(covered >= viewport * 1.5);
            assert!(covered - height(ahead).unwrap() < viewport * 1.5);
            let order = super::decode_order(53, ahead, 8_000_000, dimensions);
            assert!(order.starts_with(&(53..=53 + ahead).collect::<Vec<_>>()));
        }
        assert_eq!(strip_ahead(0., 1080., |_| Some(1.)), super::MAX_STRIPS - 1);
    }

    #[test]
    fn zoom_is_physical_and_auto_never_upscales() {
        for dpi in [1., 1.25, 1.5, 1.75, 2.] {
            for width in [721, 800, 1536, 2048] {
                assert_eq!(
                    (display_width(576., width, dpi, true, 0) * dpi).round(),
                    width as f32
                );
                assert!(display_width(920., width, dpi, false, 0) * dpi <= width as f32 + 0.01);
            }
        }
        assert_eq!(display_width(576., 800, 1., false, 0), 576.);
        assert_eq!(display_width(576., 800, 1.25, true, 1), 704.);
    }
    #[test]
    fn budget_keeps_current_even_when_it_fills_the_pool() {
        assert_eq!(decode_order(1, |_| Some((1000, 4000))), [1, 2, 0, 3]);
        assert_eq!(decode_order(1, |_| Some((1000, 8000))), [1, 2]);
        assert_eq!(decode_order(1, |_| Some((1200, 20000))), [1]);
        assert_eq!(decode_order(0, |_| Some((1000, 4000))), [0, 1, 2]);
        assert!(decode_order(2, |i| (i != 2).then_some((1000, 4000))).is_empty());
    }
}

impl Shell {
    pub fn clear_page(&mut self) {
        self.controls.hiding = false;
        self.controls.at_edge = false;
        self.controls.last = Instant::now();
        self.clear_chapter();
    }
    pub fn clear_chapter(&mut self) {
        self.cancel_sample();
        self.controls.reset_chapter();
        self.auto = None;
        self.page_jobs.clear();
        self.originals.clear();
        self.decode_window = None;
        self.page_rev += 1;
        self.errors.clear();
        self.trash.extend(
            self.pages
                .drain()
                .flat_map(|(_, tiles)| tiles)
                .map(|t| t.image),
        );
    }
    pub fn show_page(&mut self, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        let loaded = self.pages.contains_key(&t.page);
        if loaded {
            self.record(false, cx)
        }
        self.decode_window = None;
        self.prefetch_chapter(cx);
        cx.notify()
    }
    fn fetch_window(&mut self, ahead: usize, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        let Some(r) = &t.reading else { return };
        let page = t.page;
        let referer = r.referer;
        let private = t.private || t.session.temporary();
        let archive = t.archive.clone();
        let mut range = page_window(page, r.pages.len());
        range.end = range.end.max(page + ahead + 1);
        let queue = (page..range.end)
            .chain(range.start..page)
            .filter(|i| {
                !self.originals.contains_key(i)
                    && !self.page_jobs.contains_key(i)
                    && !self.errors.contains_key(i)
            })
            .map(|i| (i, r.pages[i].image_url.clone()))
            .collect::<Vec<_>>();
        self.page_jobs.retain(|i, _| range.contains(i));
        self.originals.retain(|i, _| range.contains(i));
        self.errors.retain(|i, _| range.contains(i));
        for (i, url) in queue {
            let engine = self.images.clone();
            let rev = self.page_rev;
            let priority = if private {
                Priority::Account
            } else if i == page {
                Priority::Page
            } else {
                Priority::Neighbor
            };
            let archive = archive.clone();
            let job = self.run(
                cx,
                async move {
                    if let Some(archive) = archive {
                        tokio::task::spawn_blocking(move || {
                            PageSource::local(archive.read(i).map_err(|e| e.to_string())?)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    } else {
                        engine.page_source(&url, referer, priority).await
                    }
                },
                move |s, result, _| {
                    if s.page_rev != rev || s.page_jobs.remove(&i).is_none() {
                        return;
                    }
                    match result {
                        Ok(file) => {
                            s.originals.insert(i, file);
                        }
                        Err(e) => {
                            s.errors.insert(i, e);
                        }
                    }
                    s.decode_window = None;
                },
            );
            self.page_jobs.insert(i, job);
        }
    }
    pub(super) fn decode_visible(&mut self, width: f32, height: f32, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        let Some(r) = &t.reading else { return };
        let page = t.page;
        let available = self.reader_width(t, width);
        let ahead = if self.library.continuous {
            // Use source metadata to request adjacent strips in parallel. Once
            // a file arrives its measured dimensions take precedence.
            let dimensions = |i: usize| {
                self.dimensions(i).or_else(|| {
                    let p = r.pages.get(i)?;
                    p.width.zip(p.height).filter(|&(w, h)| w > 0 && h > 0)
                })
            };
            let scaled = |w| {
                display_width(
                    available,
                    w,
                    self.dpi,
                    self.library.native_size,
                    self.library.zoom,
                )
            };
            let width = dimensions(page).map_or(0., |(w, _)| scaled(w));
            strip_ahead(-t.y * width, height, |offset| {
                let (w, h) = dimensions(page + offset)?;
                Some(h as f32 / w as f32 * scaled(w) + self.page_gap())
            })
        } else {
            usize::from(self.spread(available))
        }
        .min(r.pages.len().saturating_sub(page + 1));
        if self.decode_window == Some((page, ahead)) {
            return;
        }
        self.decode_window = Some((page, ahead));
        self.fetch_window(ahead, cx);
        let budget = if connection::low_memory() {
            8_000_000
        } else {
            16_000_000
        };
        let order = decode_order(page, ahead, budget, |i| self.dimensions(i));
        self.page_jobs
            .retain(|i, _| !self.originals.contains_key(i) || order.contains(i));
        self.pages.retain(|i, tiles| {
            if order.contains(i) {
                return true;
            }
            self.trash.extend(tiles.drain(..).map(|t| t.image));
            false
        });
        for i in order {
            if self.pages.contains_key(&i) || self.page_jobs.contains_key(&i) {
                continue;
            }
            let engine = self.images.clone();
            let file = self.originals[&i].clone();
            let rev = self.page_rev;
            let job = self.run(
                cx,
                async move { engine.decode_strips(file, texture).await },
                move |s, result, cx| {
                    if s.page_rev != rev || s.page_jobs.remove(&i).is_none() {
                        return;
                    }
                    match result {
                        Ok(tiles) => {
                            s.pages.insert(i, tiles);
                            if s.tab().is_some_and(|t| t.page == i) {
                                s.record(false, cx)
                            }
                        }
                        Err(e) => {
                            s.originals.remove(&i);
                            s.errors.insert(i, e);
                        }
                    }
                },
            );
            self.page_jobs.insert(i, job);
        }
    }
    pub fn zoom(&mut self, d: i32, cx: &mut Cx) {
        self.library.zoom = if d == 0 {
            self.library.native_size = false;
            0
        } else {
            (self.library.zoom + d).clamp(-6, 12)
        };
        self.adjust_zoom(cx)
    }
    pub fn native_zoom(&mut self, cx: &mut Cx) {
        self.library.native_size = true;
        self.library.zoom = 0;
        self.adjust_zoom(cx)
    }
    fn adjust_zoom(&mut self, cx: &mut Cx) {
        if let Some(t) = self.active.and_then(|id| self.tab_mut(id)) {
            t.x = 0.;
        }
        self.scroll_by(0., 0., cx);
        self.save_options(cx)
    }
    pub fn dimensions(&self, page: usize) -> Option<(u32, u32)> {
        self.originals.get(&page).map(|p| p.dimensions)
    }
    pub fn page_width(&self, page: usize, available: f32) -> f32 {
        let Some((width, _)) = self.dimensions(page) else {
            return 0.;
        };
        let available = if self.spread(available) {
            (available - self.page_gap()) / 2.
        } else {
            available
        };
        display_width(
            available,
            width,
            self.dpi,
            self.library.native_size,
            self.library.zoom,
        )
    }
    fn ratio(&self, page: usize) -> Option<f32> {
        self.dimensions(page).map(|(w, h)| h as f32 / w as f32)
    }
    // Measure the whole reader column, since adding the end controls to
    // the column shrinks the page viewport. Keep that boundary stable.
    fn strip_limit(&self, t: &Tab, visible_height: f32) -> Option<f32> {
        let n = t.reading.as_ref()?.pages.len();
        if n.saturating_sub(t.page) > MAX_STRIPS {
            return None;
        }
        let size = self.controls.reader_area.bounds().size;
        let width = f32::from(size.width);
        let height = f32::from(size.height);
        if width <= 0. || height <= 0. {
            return None;
        }
        let footer = if t.archive.is_some() {
            0.
        } else if self.immersive() {
            58. // End controls and overlay progress bar.
        } else {
            40.
        };
        strip_bottom(
            (t.page..n).map(|i| Some(self.ratio(i)? * self.page_width(i, width))),
            self.page_gap(),
            // On narrow windows the controls can wrap to a second row.
            (height - footer).min(visible_height),
        )
    }

    pub(super) fn strip_finished(&self, t: &Tab) -> bool {
        if !self.library.continuous {
            return false;
        }
        let Some(limit) = self.strip_limit(t, f32::INFINITY) else {
            return false;
        };
        let width = f32::from(self.controls.reader_area.bounds().size.width);
        t.y * self.page_width(t.page, width) + 0.5 >= limit
            && t.reading
                .as_ref()
                .is_some_and(|r| (t.page..r.pages.len()).all(|i| self.pages.contains_key(&i)))
    }

    // y is the distance from the top of the current page in units of image width.
    // Using a local anchor avoids layout changes when earlier images finish decoding.
    pub fn scroll_by(&mut self, dy: f32, dx: f32, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        let Some(reading) = &t.reading else { return };
        let size = t.viewport.bounds().size;
        let available = f32::from(size.width);
        let width = self.page_width(t.page, available);
        if width <= 0. || t.busy {
            return;
        }
        let Some(height) = self.ratio(t.page) else {
            return;
        };
        let id = t.id;
        let count = reading.pages.len();
        let mut page = t.page;
        let limit = (1. - available / width).max(0.) / 2.;
        let x = (t.x + dx / width).clamp(-limit, limit);
        let viewport = f32::from(size.height) / width;
        if !self.library.continuous {
            let t = self.tab_mut(id).unwrap();
            t.y = paged_offset(t.y, dy / width, height, viewport);
            t.x = x;
            self.save_offset(cx);
            cx.notify();
            return;
        }
        let (step, stopped) = if dy > 0. {
            forward_step(dy, t.y * width, self.strip_limit(t, f32::from(size.height)))
        } else {
            (dy, false)
        };
        let mut next = (t.y + step / width).max(0.);
        if step > 0. {
            // One wheel tick can cross several very short strips. Keep the
            // anchor in the chapter, even when the next image is pending.
            while page + 1 < count {
                let w = self.page_width(page, available);
                let Some(ratio) = self.ratio(page) else { break };
                let extent = ratio + self.page_gap() / w;
                if next < extent {
                    break;
                }
                let next_width = self.page_width(page + 1, available);
                if next_width <= 0. {
                    next = extent;
                    break;
                }
                page += 1;
                next = (next - extent) * w / next_width;
            }
        } else if step < 0.
            && t.y + step / width < 0.
            && page > 0
            && let Some(prev) = self.ratio(page - 1)
        {
            page -= 1;
            next = (prev
                + (self.page_gap() + t.y * width + step)
                    / self.page_width(page, available).max(1.))
            .max(0.);
        }
        if stopped {
            self.controls.scroll = 0.;
            self.auto = None;
            if step == 0. && dx == 0. {
                cx.notify();
                return;
            }
        }
        if dy < 0. && page == 0 && next == 0. {
            self.controls.scroll = 0.;
            self.auto = None;
        }
        if dy != 0. {
            self.controls.scrolled = Some(Instant::now())
        }
        let t = self.tab_mut(id).unwrap();
        let changed = t.page != page;
        t.page = page;
        t.x = x;
        t.y = next;
        if changed {
            self.show_page(cx)
        } else {
            self.save_offset(cx)
        }
        cx.notify()
    }
    pub fn pinned(&self, t: &Tab) -> Option<usize> {
        let ch = t.book.as_ref()?.chapters.get(t.chapter)?;
        self.library
            .pins
            .iter()
            .position(|p| p.matches(&t.seed.id, &ch.number, ch.volume.as_deref(), t.page))
    }
    pub fn pin(&mut self, cx: &mut Cx) {
        if self
            .tab()
            .is_some_and(|t| t.archive.is_some() || t.session.temporary())
        {
            return;
        }
        let Some(t) = self.tab() else { return };
        if let Some(index) = self.pinned(t) {
            self.library.pins.remove(index);
        } else if let Some(ch) = t.book.as_ref().and_then(|b| b.chapters.get(t.chapter)) {
            let mark = Bookmark {
                id: t.seed.id.clone(),
                title: t.seed.title.clone(),
                kind: t.seed.kind.clone(),
                cover: t.seed.cover_url.clone(),
                number: ch.number.clone(),
                volume: ch.volume.clone(),
                page: t.page,
                preferred: Some(ch.editions[t.reading.as_ref().unwrap().edition].identity()),
                favorite: false,
            };
            self.library.pins.insert(0, mark);
        }
        self.persist(cx)
    }
    pub fn animate(&mut self, w: &mut Window, cx: &mut Cx) {
        if !w.is_window_active() {
            self.auto = None;
            return;
        }
        if self.controls.scroll.abs() > 0.1 {
            let step = self.controls.scroll * 0.32;
            self.controls.scroll -= step;
            self.scroll_by(step, 0., cx);
            w.request_animation_frame();
        }
        if let Some((origin, previous)) = self.auto {
            let now = Instant::now();
            let step = auto_step(f32::from(w.mouse_position().y) - origin, now - previous);
            self.auto = Some((origin, now));
            if step != 0. {
                self.scroll_by(step, 0., cx);
                w.request_animation_frame();
            }
        }
    }
}
