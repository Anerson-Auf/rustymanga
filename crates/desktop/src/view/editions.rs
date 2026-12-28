use super::*;
use application::catalog::EditionIndex;
use domain::MangaId;
use std::collections::HashSet;

pub(crate) struct Sources {
    index: EditionIndex,
    verification: Option<Job>,
    pub feed: Option<application::timeline::Feed>,
    pub skipped: HashMap<String, Vec<String>>,
    raw: Vec<SearchResult>,
    seen: HashSet<MangaId>,
    grouped: HashMap<MangaId, Vec<MangaId>>,
    pub tab: Option<usize>,
    pub(super) input: Entity<InputState>,
    job: Option<Job>,
    message: String,
    candidate: Option<(MangaId, String)>,
}
impl Sources {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        Self {
            index: EditionIndex::default(),
            verification: None,
            feed: None,
            skipped: HashMap::new(),
            raw: vec![],
            seen: HashSet::new(),
            grouped: HashMap::new(),
            tab: None,
            input: cx.new(|cx| {
                InputState::new(window, cx).placeholder(tr!("Title URL", "Ссылка на произведение"))
            }),
            job: None,
            message: String::new(),
            candidate: None,
        }
    }
    pub fn ids(&self, id: &MangaId) -> &[MangaId] {
        self.grouped.get(id).map_or(&[], Vec::as_slice)
    }
    pub fn reset(&mut self) {
        self.verification = None;
        self.index = EditionIndex::default();
        self.feed = None;
        self.skipped.clear();
        self.raw.clear();
        self.seen.clear();
        self.grouped.clear();
        self.cancel();
    }
    pub fn append(&mut self, rows: Vec<SearchResult>) {
        self.raw
            .extend(rows.into_iter().filter(|r| self.seen.insert(r.id.clone())));
    }
    pub fn cancel(&mut self) {
        self.tab = None;
        self.job = None;
        self.candidate = None;
        self.message.clear();
    }
}

fn manga_link(raw: &str) -> Option<MangaId> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let path = url.path().trim_matches('/');
    let parts = path.split('/').collect::<Vec<_>>();
    let (site, slug) = match (url.host_str()?, parts.as_slice()) {
        ("mangalib.me", ["ru", "manga", slug] | ["manga", slug] | ["ru", slug] | [slug]) => {
            ("mangalib", *slug)
        }
        (host, ["ru", "manga", slug] | ["manga", slug] | ["ru", slug] | [slug])
            if sources::mangalib::SLASHLIB_HOSTS.contains(&host) =>
        {
            ("slashlib", *slug)
        }
        ("remanga.org", ["manga", slug] | ["manga", slug, "main"]) => ("remanga", *slug),
        ("mangabuff.ru", ["manga", slug]) => ("mangabuff", *slug),
        ("readmanga.me", [slug]) => ("readmanga", *slug),
        ("com-x.life", [slug])
            if slug.ends_with(".html") && slug.split_once('-')?.0.parse::<u64>().is_ok() =>
        {
            ("com-x.life", *slug)
        }
        _ => return None,
    };
    // ReManga includes a literal <dd.mm.yyyy> prefix on some title IDs.
    let decoded = if site == "remanga" {
        slug.replace("%3C", "<")
            .replace("%3c", "<")
            .replace("%3E", ">")
            .replace("%3e", ">")
    } else {
        slug.to_owned()
    };
    let slug = if let Some(prefix) = decoded.strip_prefix('<') {
        let (date, name) = prefix.split_once('>')?;
        if site != "remanga"
            || date.len() != 10
            || !date.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 2 | 5) {
                    b == b'.'
                } else {
                    b.is_ascii_digit()
                }
            })
        {
            return None;
        }
        name
    } else {
        &decoded
    };
    if slug.is_empty()
        || slug.len() > 256
        || !slug
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return None;
    }
    let external_id = match site {
        "mangabuff" => format!("/manga/{slug}"),
        "com-x.life" | "readmanga" => format!("/{slug}"),
        _ => decoded,
    };
    Some(MangaId {
        source: SourceId::new(site),
        external_id,
    })
}

// Keep one return point, even when following several recommendations in a row.
// Move the existing catalog data here, retaining no rendered covers or page textures.
pub(crate) struct Similar {
    index: EditionIndex,
    feed: Option<application::timeline::Feed>,
    skipped: HashMap<String, Vec<String>>,
    flexible: bool,
    pub seed: SearchResult,
    section: Section,
    query: String,
    text: String,
    sort: Sort,
    facets: Vec<FacetFilter>,
    credit: Option<(SourceId, domain::manga::Credit)>,
    scroll: ScrollHandle,
    offset: usize,
    batch: u32,
    more: bool,
    pending: bool,
    failed: Vec<String>,
    raw: Vec<SearchResult>,
}
impl Shell {
    pub(super) fn similar_to(
        &mut self,
        seed: SearchResult,
        facets: Vec<Facet>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let prior = if let Some(mut prior) = self.landing.similar.take() {
            prior.seed = seed;
            prior
        } else {
            Similar {
                seed,
                index: std::mem::take(&mut self.editions.index),
                feed: self.editions.feed.take(),
                skipped: std::mem::take(&mut self.editions.skipped),
                flexible: self.picker.flexible,
                section: self.section,
                query: self.query.clone(),
                text: self.input.read(cx).value().to_string(),
                sort: self.library.filters.sort,
                facets: std::mem::take(&mut self.picker.applied),
                credit: self.credit.take(),
                scroll: std::mem::take(&mut self.landing.catalog_scroll),
                offset: self.offset,
                batch: self.batch,
                more: self.more,
                pending: self.pending > 0,
                failed: std::mem::take(&mut self.failed),
                raw: std::mem::take(&mut self.editions.raw),
            }
        };
        self.find_facets(facets, w, cx);
        self.landing.similar = Some(prior);
    }
    pub(super) fn leave_similar(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(mut prior) = self.landing.similar.take() else {
            return;
        };
        self.queries.clear();
        self.search_id += 1;
        self.pending = 0;
        self.query = prior.query;
        self.input
            .update(cx, |field, cx| field.set_value(prior.text, w, cx));
        w.focus(&self.focus, cx);
        self.credit = prior.credit;
        self.library.filters.sort = prior.sort;
        self.picker.applied = prior.facets;
        self.editions.reset();
        self.editions.index = prior.index;
        self.editions.feed = prior.feed;
        self.editions.skipped = prior.skipped;
        self.picker.flexible = prior.flexible;
        prior.raw.retain(|t| self.allowed(t));
        self.editions.append(prior.raw);
        self.regroup();
        self.failed = prior.failed;
        self.batch = prior.batch;
        self.more = prior.more;
        self.section = prior.section;
        self.verify_editions(cx);
        self.rebuild_list();
        self.offset = prior
            .offset
            .min(self.count().saturating_sub(1) / self.per_page * self.per_page);
        if prior.pending && self.section == Section::Catalog {
            self.search_current(self.query.clone(), self.batch, cx);
        } else {
            self.refresh_covers(cx);
        }
        self.landing.catalog_scroll = prior.scroll;
        self.persist(cx);
    }
    // Search results and the reader remain usable while possible alternate titles
    // are verified. Resetting the search drops the job and its callback.
    pub(crate) fn verify_editions(&mut self, cx: &mut Cx) {
        if self.editions.verification.is_some() {
            return;
        }
        let count = self.editions.raw.len();
        let ids = self.editions.index.candidates(&self.editions.raw);
        if ids.is_empty() {
            return;
        }
        let registry = self.registry.clone();
        let mut index = self.editions.index.clone();
        self.editions.verification = Some(self.run(
            cx,
            async move {
                index.resolve(&registry, ids).await;
                index
            },
            move |s, index, cx| {
                s.editions.verification = None;
                s.editions.index = index;
                let old = s.results.len();
                s.regroup();
                if s.section == Section::Catalog && s.results.len() != old {
                    if s.more
                        && s.pending == 0
                        && s.results.len() < s.offset + s.per_page
                        && let Some(feed) = s.editions.feed.take()
                    {
                        s.catalog_batch(feed, s.search_id, 0, cx);
                    } else if s.offset >= s.results.len() && s.pending == 0 {
                        s.offset = s.results.len().saturating_sub(1) / s.per_page * s.per_page;
                    }
                    if s.active.is_none() {
                        s.refresh_covers(cx);
                    }
                }
                if s.editions.raw.len() > count {
                    s.verify_editions(cx);
                }
            },
        ));
    }

    pub fn regroup(&mut self) {
        self.results.clear();
        self.editions.grouped.clear();
        for group in self
            .library
            .group_catalog(&self.editions.raw, &self.editions.index)
        {
            if let Some(Similar { seed, .. }) = &self.landing.similar
                && group.iter().any(|entry| {
                    entry.id == seed.id
                        || normalized(&entry.title) == normalized(&seed.title)
                        || self
                            .library
                            .work(&seed.id)
                            .is_some_and(|w| w.matches(&entry.id))
                })
            {
                continue;
            }
            let item = group[0];
            if group.len() > 1 {
                self.editions.grouped.insert(
                    item.id.clone(),
                    group.iter().map(|t| t.id.clone()).collect(),
                );
            }
            self.results.push(item.clone());
        }
    }

    fn verify_link(&mut self, cx: &mut Cx) {
        let raw = self.editions.input.read(cx).value();
        self.editions.candidate = None;
        self.editions.job = None;
        let Some(id) = manga_link(&raw) else {
            self.editions.message = tr!(
                "Enter the HTTPS URL of a title on one of the six sites",
                "Нужна HTTPS-ссылка на карточку одного из шести сайтов"
            )
            .into();
            cx.notify();
            return;
        };
        let Some(site) = self.registry.get(&id.source) else {
            return;
        };
        self.editions.message = tr!("Checking title…", "Проверяем карточку…").into();
        self.editions.job = Some(self.run(
            cx,
            async move {
                let info = site.get_info(&id.external_id).await.ok()?;
                Some((id, info.title))
            },
            |s, result, _| {
                s.editions.job = None;
                s.editions.message = if result.is_some() {
                    String::new()
                } else {
                    tr!(
                        "Couldn’t open the title. Check the URL and access.",
                        "Не удалось открыть карточку. Проверьте ссылку и доступ."
                    )
                    .into()
                };
                s.editions.candidate = result;
            },
        ));
        cx.notify();
    }

    fn refresh_editions(&mut self, cx: &mut Cx) {
        let Some(index) = self.tabs.iter().position(|t| Some(t.id) == self.active) else {
            return;
        };
        let old = self.tabs.remove(index);
        self.regroup();
        self.open(old.seed, cx);
        if let Some(mut tab) = self.tabs.pop() {
            tab.fixed = old.fixed;
            self.editions.tab = Some(tab.id);
            self.tab_scroll.scroll_to_item(index);
            self.tabs.insert(index, tab);
        }
        self.persist(cx);
    }

    fn choose_priority(&mut self, pref: Option<Preference>, cx: &mut Cx) {
        let Some(tab) = self.tab() else { return };
        if tab.session.temporary() {
            self.tab_mut(tab.id).unwrap().preferred = pref;
            cx.notify();
            return;
        }
        let seed = tab.seed.clone();
        if let Some(book) = tab.book.clone() {
            self.library.track(&seed, &book);
        }
        self.library.work_mut(&seed).priority = pref.clone();
        for tab in &mut self.tabs {
            if self
                .library
                .work(&seed.id)
                .is_some_and(|w| w.matches(&tab.seed.id))
            {
                tab.preferred = pref.clone();
            }
        }
        let mark_id = self.library.find(&seed.id).map(|m| m.id.clone());
        if let Some(mark) = self
            .library
            .history
            .iter_mut()
            .find(|m| Some(&m.id) == mark_id.as_ref())
        {
            mark.preferred = pref;
        }
        self.persist(cx);
    }

    pub(super) fn edition_panel(&self, t: &Tab, cx: &mut Cx) -> Div {
        let id = t.id;
        let open = self.editions.tab == Some(id);
        let mut box_ = col().gap_2().flex_shrink_0().child(
            row().flex_wrap().child(
                btn(
                    "editions",
                    if open {
                        tr!("Hide sources", "Скрыть источники")
                    } else {
                        tr!("Manage sources", "Управление источниками")
                    },
                    open,
                )
                .bg(rgb(RAISED))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.editions.cancel();
                    if !open {
                        s.editions.tab = Some(id);
                        s.editions.input.update(cx, |v, cx| v.set_value("", w, cx));
                    }
                    w.focus(&s.focus, cx);
                    cx.notify()
                })),
            ),
        );
        if !open {
            return box_;
        }
        let seed = t.seed.clone();
        let work = self.library.work(&seed.id);
        let selected = work.and_then(|w| w.priority.as_ref());
        box_ = box_.bg(rgb(PANEL)).rounded_lg().p_2();
        let mut ids = self
            .library
            .edition_plan(&seed.id, self.editions.ids(&seed.id))
            .direct;
        let mut teams = Vec::new();
        if let Some(book) = &t.book {
            for chapter in &book.chapters {
                for e in &chapter.editions {
                    let mid = &e.chapter.manga_id;
                    if !ids.contains(mid) {
                        ids.push(mid.clone());
                    }
                    if !e.translation.access.locked()
                        && e.translation
                            .team
                            .as_ref()
                            .is_some_and(|name| !name.trim().is_empty())
                    {
                        let key = e.identity();
                        if !teams
                            .iter()
                            .any(|p: &Preference| p.source == key.source && p.team == key.team)
                        {
                            teams.push(key);
                        }
                    }
                }
            }
        }
        for (i, mid) in ids.into_iter().enumerate() {
            let coverage = t
                .book
                .as_ref()
                .map(|b| b.coverage(&mid))
                .unwrap_or_default();
            let text = match (coverage.first, coverage.last) {
                (Some(a), Some(b)) => format_ui!(
                    "Ch. {a}–{b} · {} of {} available",
                    "Гл. {a}–{b} · открыто {} из {}",
                    coverage.available,
                    coverage.total
                ),
                _ if t.discovering => tr!("Loading…", "Загружаем…").to_string(),
                _ => tr!("No chapter information", "Нет данных о главах").to_string(),
            };
            let primary = seed.id.source == mid.source;
            let name = source(&mid.source);
            let priority = Preference {
                source: mid.source.clone(),
                branch: String::new(),
                team: None,
            };
            let active = selected == Some(&priority);
            let seed = seed.clone();
            box_ = box_.child(
                col()
                    .gap_1()
                    .child(
                        row()
                            .flex_wrap()
                            .child(
                                btn(
                                    ("site-first", i),
                                    format!("{}{}", if active { "✓ " } else { "" }, name),
                                    active,
                                )
                                .tooltip(|w, cx| {
                                    Tooltip::new(tr!(
                                        "Prefer this source",
                                        "Использовать в первую очередь"
                                    ))
                                    .build(w, cx)
                                })
                                .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        s.choose_priority(Some(priority.clone()), cx)
                                    },
                                )),
                            )
                            .when(!primary, |r| {
                                r.child(
                                    btn(("detach", i), tr!("Unlink", "Отделить"), false).on_click(
                                        cx.listener(move |s, _, _, cx| {
                                            if s.library.detach(&seed, &mid) {
                                                s.refresh_editions(cx)
                                            }
                                        }),
                                    ),
                                )
                            }),
                    )
                    .child(label(text)),
            );
        }
        let mut prefs = row().flex_wrap().gap_1().child(
            btn("default-sources", tr!("Auto", "Авто"), selected.is_none())
                .on_click(cx.listener(|s, _, _, cx| s.choose_priority(None, cx))),
        );
        for (i, team) in teams.into_iter().enumerate() {
            let active = selected.is_some_and(|p| p.source == team.source && p.team == team.team);
            let name = format!(
                "{}{} · {}",
                if active { "✓ " } else { "" },
                team.team.as_deref().unwrap_or_default(),
                source(&team.source)
            );
            prefs = prefs.child(
                btn(("team", i), name.clone(), active)
                    .max_w_full()
                    .truncate()
                    .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.choose_priority(Some(team.clone()), cx)),
                    ),
            );
        }
        box_ = box_
            .child(label(tr!(
                "Try the selected site or team first",
                "Сначала выбранный сайт или команда"
            )))
            .child(prefs)
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.editions.input)),
                    )
                    .child(
                        btn("lookup", tr!("Check", "Проверить"), false)
                            .bg(rgb(RAISED))
                            .on_click(cx.listener(|s, _, _, cx| s.verify_link(cx))),
                    ),
            );
        if !self.editions.message.is_empty() {
            box_ = box_.child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(self.editions.message.clone()),
            );
        }
        if let Some((mid, title)) = &self.editions.candidate {
            let mid = mid.clone();
            box_ = box_
                .child(
                    div()
                        .text_sm()
                        .child(format!("{} · {title}", source(&mid.source))),
                )
                .child(
                    btn(
                        "attach",
                        tr!("Same manga · link editions", "Это та же манга · связать"),
                        true,
                    )
                    .max_w_full()
                    .truncate()
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if manga_link(&s.editions.input.read(cx).value()).as_ref() != Some(&mid) {
                            s.verify_link(cx);
                            return;
                        }
                        match s.library.attach(&seed, &mid) {
                            Ok(()) => {
                                w.focus(&s.focus, cx);
                                s.refresh_editions(cx)
                            }
                            Err(e) => {
                                s.editions.message = e.into();
                                cx.notify()
                            }
                        }
                    })),
                );
        }
        box_
    }
}

#[cfg(test)]
mod tests {
    use super::manga_link;
    #[test]
    fn only_known_title_links() {
        for (link, site, id) in [
            (
                "https://mangalib.me/ru/manga/1--test?section=chapters",
                "mangalib",
                "1--test",
            ),
            ("https://slashlib.me/ru/1--test", "slashlib", "1--test"),
            (
                "https://v2.slashlib.me/ru/manga/1--test",
                "slashlib",
                "1--test",
            ),
            (
                "https://v2.shlib.life/ru/manga/1--test",
                "slashlib",
                "1--test",
            ),
            ("https://remanga.org/manga/test/", "remanga", "test"),
            (
                "https://remanga.org/manga/the-cost-of-violence/main",
                "remanga",
                "the-cost-of-violence",
            ),
            (
                "https://remanga.org/manga/<17.06.2026>red-shirt/main",
                "remanga",
                "<17.06.2026>red-shirt",
            ),
            (
                "https://remanga.org/manga/%3C17.06.2026%3Ered-shirt/",
                "remanga",
                "<17.06.2026>red-shirt",
            ),
            (
                "https://com-x.life/123-test.html",
                "com-x.life",
                "/123-test.html",
            ),
            (
                "https://mangabuff.ru/manga/laki-miya/",
                "mangabuff",
                "/manga/laki-miya",
            ),
            ("https://readmanga.me/test", "readmanga", "/test"),
        ] {
            let m = manga_link(link).unwrap();
            assert_eq!(m.source.as_str(), site);
            assert_eq!(m.external_id, id);
        }
        for link in [
            "https://mangabuff.ru/manga/test/1/1",
            "https://mangabuff.ru.fake/manga/test",
            "https://v2.shlib.life.fake/ru/manga/test",
            "https://v2.slashlib.me/ru/test/read/v1/c17",
            "https://a@remanga.org/manga/book",
            "https://readmanga.me/a%2Fb",
            "https://remanga.org/manga/%3C17.06.2026%3Ea%2Fb/main",
        ] {
            assert!(manga_link(link).is_none());
        }
    }
}
