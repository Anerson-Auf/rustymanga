use super::*;
use domain::MangaId;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Cover {
    url: String,
    pub(super) poster: Option<Texture>,
    backdrop: Option<(Texture, u32)>,
    job: Option<(bool, Job)>,
    failed: Option<Instant>,
}

impl Cover {
    fn release(self, trash: &mut Vec<Arc<RenderImage>>) {
        if let Some(t) = self.poster {
            trash.push(t.image);
        }
        if let Some((t, _)) = self.backdrop {
            trash.push(t.image);
        }
    }

    fn prepare(
        &mut self,
        url: String,
        background: bool,
        trash: &mut Vec<Arc<RenderImage>>,
    ) -> bool {
        if self.url != url {
            std::mem::take(self).release(trash);
            self.url = url;
        }
        if self.job.as_ref().is_some_and(|(bg, _)| *bg != background) {
            self.job = None;
        }
        if !background && let Some((t, _)) = self.backdrop.take() {
            trash.push(t.image);
        }
        self.job.is_none()
            && (self.poster.is_none() || (background && self.backdrop.is_none()))
            && self
                .failed
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
    }
}

type Covers = HashMap<MangaId, Cover>;

// A temporary shrink should not evict the rows we just drew. Never fetch
// off-screen rows, or retain them across navigation to a different list.
fn retain_rows(current: &mut Covers, previous: Covers, trash: &mut Vec<Arc<RenderImage>>) {
    for (id, c) in previous {
        if current.len() < grid::MAX_COVERS && c.poster.is_some() && !current.contains_key(&id) {
            current.insert(id, c);
        } else {
            c.release(trash);
        }
    }
}

impl Shell {
    pub(super) fn backdrop(&self) -> Option<&(Texture, u32)> {
        self.covers.values().find_map(|c| c.backdrop.as_ref())
    }

    pub(super) fn clear_covers(&mut self) {
        self.preview.dismiss();
        for (_, c) in self.covers.drain() {
            c.release(&mut self.trash);
        }
    }

    pub(super) fn refresh_covers(&mut self, cx: &mut Cx) {
        self.preview.dismiss();
        self.sync_covers(false, cx);
    }

    pub(super) fn resize_covers(&mut self, cx: &mut Cx) {
        self.preview.dismiss();
        self.sync_covers(true, cx);
    }

    pub(super) fn restore_covers(&mut self, cx: &mut Cx) {
        if self.tab().is_none_or(|t| t.reading.is_none())
            && (self.active.is_some()
                || !matches!(self.section, Section::Downloads | Section::Sources))
        {
            self.sync_covers(self.active.is_none() && self.section != Section::Home, cx);
        }
    }

    fn sync_covers(&mut self, keep_rows: bool, cx: &mut Cx) {
        let mut previous = std::mem::take(&mut self.covers);
        let hero = (self.section == Section::Home && self.active.is_none())
            .then(|| self.hero_id())
            .flatten();
        for item in self.list() {
            let Some(url) = item.cover_url.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let id = item.id;
            if self.covers.contains_key(&id) {
                continue;
            }
            let background = hero.as_ref() == Some(&id)
                || (self.active.is_some() && self.library.collection.backdrop);
            let mut c = previous.remove(&id).unwrap_or_default();
            if c.prepare(url, background, &mut self.trash)
                && let Some(source) = self.registry.get(&id.source)
            {
                let key = id.clone();
                let engine = self.images.clone();
                let url = c.url.clone();
                c.job = Some((
                    background,
                    self.run(
                        cx,
                        async move {
                            engine
                                .load_with(
                                    &url,
                                    source.referer(),
                                    400,
                                    Priority::Cover,
                                    move |img| {
                                        let backdrop =
                                            background.then(|| view::tabs::make_background(&img));
                                        (texture(img), backdrop)
                                    },
                                )
                                .await
                                .ok()
                                .flatten()
                        },
                        move |s, img, _| {
                            // Dropping a slot cancels both its task and callback via Shell::run.
                            let Some(c) = s.covers.get_mut(&key) else {
                                return;
                            };
                            c.job = None;
                            if let Some((poster, backdrop)) = img {
                                c.failed = None;
                                c.poster.get_or_insert(poster);
                                c.backdrop = backdrop;
                            } else {
                                c.failed = Some(Instant::now());
                            }
                        },
                    ),
                ));
            }
            self.covers.insert(id, c);
        }
        if keep_rows {
            retain_rows(&mut self.covers, previous, &mut self.trash);
        } else {
            for c in previous.into_values() {
                c.release(&mut self.trash);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, Cover, Covers, Duration, Instant, Job, MangaId, SourceId, grid, retain_rows, texture,
    };

    fn ready() -> Cover {
        Cover {
            url: "cover".into(),
            poster: Some(texture(image::RgbaImage::new(1, 1))),
            ..Default::default()
        }
    }

    fn id(n: usize) -> MangaId {
        MangaId {
            source: SourceId::new("test"),
            external_id: n.to_string(),
        }
    }

    #[test]
    fn shrinking_and_restoring_reuses_the_same_textures_within_budget() {
        let mut rows: Covers = (0..33).map(|i| (id(i), ready())).collect();
        let last = rows[&id(32)].poster.as_ref().unwrap().image.clone();
        let mut trash = vec![];
        for visible in [8, 24, 6, 33] {
            let mut page = Covers::new();
            for i in 0..visible {
                let mut c = rows.remove(&id(i)).unwrap();
                assert!(!c.prepare("cover".into(), false, &mut trash));
                page.insert(id(i), c);
            }
            retain_rows(&mut page, rows, &mut trash);
            rows = page;
        }
        assert!(trash.is_empty());
        assert!(Arc::ptr_eq(
            &last,
            &rows[&id(32)].poster.as_ref().unwrap().image
        ));
        retain_rows(
            &mut rows,
            (33..80).map(|i| (id(i), ready())).collect(),
            &mut trash,
        );
        assert_eq!(rows.len(), grid::MAX_COVERS);
        assert_eq!(trash.len(), 80 - grid::MAX_COVERS);
    }

    #[test]
    fn focus_reuses_pending_jobs_and_retries_only_after_cooldown() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let task = rt.spawn(std::future::pending::<()>());
        let mut c = Cover {
            url: "cover".into(),
            job: Some((false, Job(task.abort_handle(), Arc::new(())))),
            ..Default::default()
        };
        let mut trash = vec![];
        assert!(!c.prepare("cover".into(), false, &mut trash));
        assert!(c.job.is_some());
        c.job = None;
        c.failed = Some(Instant::now());
        assert!(!c.prepare("cover".into(), false, &mut trash));
        c.failed = Some(Instant::now() - Duration::from_secs(6));
        assert!(c.prepare("cover".into(), false, &mut trash));
    }

    #[test]
    fn switching_hero_and_replacing_url_release_only_obsolete_images() {
        let mut c = ready();
        let mut trash = vec![];
        c.backdrop = Some((texture(image::RgbaImage::new(1, 1)), 0));
        assert!(!c.prepare("cover".into(), true, &mut trash));
        assert!(!c.prepare("cover".into(), false, &mut trash));
        assert!(c.poster.is_some() && c.backdrop.is_none());
        assert_eq!(trash.len(), 1);
        assert!(c.prepare("new".into(), false, &mut trash));
        assert!(c.poster.is_none());
        assert_eq!(trash.len(), 2);
    }
}
