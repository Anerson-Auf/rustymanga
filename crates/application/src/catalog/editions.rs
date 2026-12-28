use crate::{
    SourceRegistry,
    reader::{known_kind, title_key},
};
use domain::{MangaId, SearchResult};
use futures::{StreamExt, stream};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Lives for one search. No covers, descriptions or persistent library links.
#[derive(Clone, Default)]
pub struct EditionIndex {
    names: HashMap<MangaId, Option<String>>,
}

fn original(name: &str) -> Option<String> {
    let name = title_key(name);
    let native = name
        .chars()
        .filter(|c| matches!(c, '가'..='힣' | '一'..='鿿' | 'ぁ'..='ヿ'));
    (native.take(5).count() >= 5).then_some(name)
}

fn words(row: &SearchResult) -> HashSet<String> {
    [
        Some(&row.title),
        row.english_title.as_ref(),
        row.original_title.as_ref(),
    ]
    .into_iter()
    .flatten()
    .flat_map(|name| name.split(|c: char| !c.is_alphanumeric()))
    .filter(|s| s.chars().count() >= 3)
    .map(str::to_lowercase)
    .filter(|s| {
        !matches!(
            s.as_str(),
            "and"
                | "the"
                | "from"
                | "for"
                | "with"
                | "that"
                | "как"
                | "для"
                | "что"
                | "это"
                | "или"
        )
    })
    .take(40)
    .collect()
}

pub(crate) fn compatible_format(a: &SearchResult, b: &SearchResult) -> bool {
    !matches!((a.year,b.year), (Some(x),Some(y)) if x!=y)
        && !matches!((known_kind(&a.kind), known_kind(&b.kind)), (Some(x),Some(y)) if x!=y)
}

impl EditionIndex {
    pub fn original(&self, id: &MangaId) -> Option<&str> {
        self.names.get(id)?.as_deref()
    }

    pub(crate) fn key(&self, row: &SearchResult) -> Option<String> {
        row.original_title
            .as_deref()
            .and_then(original)
            .or_else(|| self.original(&row.id).map(str::to_owned))
    }

    // Shared words are a reason to check metadata, never evidence to merge.
    pub fn candidates(&self, rows: &[SearchResult]) -> Vec<MangaId> {
        let mut postings: HashMap<String, Vec<usize>> = HashMap::new();
        let mut pairs = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if !matches!(row.id.source.as_str(), "mangalib" | "remanga" | "slashlib") {
                continue;
            }
            let mut hits = HashMap::new();
            for word in words(row) {
                let prior = postings.entry(word).or_default();
                if prior.len() < 32 {
                    for &j in prior.iter() {
                        if row.id.source != rows[j].id.source {
                            *hits.entry(j).or_insert(0) += 1;
                        }
                    }
                    prior.push(i);
                }
            }
            for (j, count) in hits {
                let other = &rows[j];
                if count >= 3
                    && compatible_format(row, other)
                    && title_key(&row.title) != title_key(&other.title)
                    && ![row, other]
                        .iter()
                        .any(|r| self.names.get(&r.id).is_some_and(Option::is_none))
                {
                    pairs.push((std::cmp::Reverse(count), j, i));
                }
            }
        }
        pairs.sort_unstable();
        let mut ids = Vec::new();
        for (_, j, i) in pairs {
            for r in [&rows[j], &rows[i]] {
                if self.key(r).is_none() && !ids.contains(&r.id) {
                    ids.push(r.id.clone());
                }
            }
            if ids.len() >= 3 {
                break;
            }
        }
        ids
    }

    pub async fn verify(&mut self, registry: &SourceRegistry, rows: &[SearchResult]) {
        self.resolve(registry, self.candidates(rows)).await;
    }

    pub async fn resolve(&mut self, registry: &SourceRegistry, ids: Vec<MangaId>) {
        let mut requests = stream::iter(ids)
            .map(|id| async move {
                let name = async {
                    let source = registry.get(&id.source)?;
                    let names = tokio::time::timeout(
                        Duration::from_secs(3),
                        source.original_names(&id.external_id),
                    )
                    .await
                    .ok()?
                    .ok()?;
                    let mut keys = names.iter().filter_map(|s| original(s));
                    let first = keys.next()?;
                    keys.all(|key| key == first).then_some(first)
                }
                .await;
                (id, name)
            })
            .buffer_unordered(2);
        while let Some((id, name)) = requests.next().await {
            self.names.insert(id, name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::Library;
    use domain::{MangaKind, SourceId};
    fn title(site: &str, title: &str, english: &str) -> SearchResult {
        SearchResult {
            id: MangaId {
                source: SourceId::new(site),
                external_id: site.into(),
            },
            title: title.into(),
            english_title: Some(english.into()),
            original_title: None,
            cover_url: None,
            rating: None,
            kind: Some(MangaKind::Manhwa),
            year: Some(2026),
        }
    }

    #[test]
    fn dash_spacing_does_not_remove_punctuation_or_numbers() {
        for variant in [
            "Игра — убийство",
            "Игра–убийство",
            "игра ‑ убийство",
            "Игра - убийство!",
        ] {
            assert_eq!(title_key(variant), title_key("игра-убийство"));
        }
        assert_ne!(title_key("Игра 1-2"), title_key("Игра 12"));
        assert_ne!(title_key("Игра - 2"), title_key("Игра 2"));
    }

    #[test]
    fn dash_variants_keep_all_three_sources_in_one_card() {
        let mut ml = title(
            "mangalib",
            "Для меня игра — убийство",
            "To me, the game is murder",
        );
        ml.original_title = ml.english_title.clone();
        ml.year = None;
        let mut buff = title("mangabuff", "Для меня игра - убийство", "");
        buff.english_title = None;
        buff.year = None;
        let mut re = title(
            "remanga",
            "Для меня игра - убийство",
            "To me, the game is murder.",
        );
        re.original_title = Some("내게 게임은 살인이다 / Naege game-eun sal-in-ida / To Me, Games Are Murder / CAGE: Murderous Level Up / Game Over (wuwang)".into());
        re.year = Some(2021);
        let mut lib = Library::default();
        for order in [
            [&ml, &buff, &re],
            [&ml, &re, &buff],
            [&re, &buff, &ml],
            [&re, &ml, &buff],
            [&buff, &ml, &re],
            [&buff, &re, &ml],
        ] {
            let rows = order.map(Clone::clone);
            assert_eq!(lib.group_results(&rows[..2]).len(), 1);
            let groups = lib.group_results(&rows);
            assert_eq!(groups.len(), 1);
            let ids = groups[0].iter().map(|r| r.id.clone()).collect::<Vec<_>>();
            assert_eq!(ids[0], rows[0].id);
            assert_eq!(lib.edition_plan(&ids[0], &ids).direct.len(), 3);
        }
        let mut sequel = buff.clone();
        sequel.title.push_str(" 2");
        assert_eq!(lib.group_results(&[ml.clone(), sequel]).len(), 2);
        let mut other = ml.clone();
        other.original_title = Some("다른 작품입니다".into());
        assert_eq!(lib.group_results(&[other, re.clone()]).len(), 2);
        let mut index = EditionIndex::default();
        index
            .names
            .insert(ml.id.clone(), original("다른 작품입니다"));
        assert_eq!(lib.group_catalog(&[ml.clone(), re], &index).len(), 2);
        lib.work_mut(&ml).excluded.push(buff.id.clone());
        assert_eq!(lib.group_results(&[ml, buff]).len(), 2);
    }

    #[test]
    fn english_article_and_missing_translation_do_not_split_pick_me_up() {
        let mut ml = title("mangalib", "Выбери меня!", "Pick Me Up!");
        ml.original_title = Some("pigmieob!".into());
        ml.year = None;
        let mut re = title("remanga", "Выбери меня!", "The Pick Me Up!");
        re.year = Some(2022);
        let mut buff = title("mangabuff", "Выбери меня!", "");
        buff.english_title = None;
        buff.year = None;
        let mut other_ml = title("mangalib", "Выбери меня", "Pick me");
        other_ml.kind = Some(MangaKind::Other("Комикс".into()));
        other_ml.original_title = Some("HorrorTale pick me".into());
        other_ml.id.external_id = "164027--horrortale-pick-me".into();
        let mut other_re = title("remanga", "Выбери меня", "Pick me");
        other_re.kind = Some(MangaKind::Other("Другое".into()));
        other_re.original_title = Some("Undertale".into());
        other_re.id.external_id = "pick-me".into();
        other_re.year = Some(2018);
        let lib = Library::default();
        for order in [
            [&re, &ml, &buff],
            [&re, &buff, &ml],
            [&ml, &re, &buff],
            [&ml, &buff, &re],
            [&buff, &re, &ml],
            [&buff, &ml, &re],
        ] {
            let mut rows = order.map(Clone::clone).to_vec();
            assert_eq!(lib.group_results(&rows).len(), 1);
            let r = rows.iter_mut().find(|r| r.id == re.id).unwrap();
            r.original_title =
                Some("픽 미 업! / Infinite Gacha / Pick Me Up! / Me Escolhe!".into());
            rows.extend([other_ml.clone(), other_re.clone()]);
            let groups = lib.group_results(&rows);
            assert_eq!(groups.len(), 3);
            assert_eq!(groups[0].len(), 3);
            assert_eq!(groups[0][0].id, rows[0].id);
        }
        re.original_title = Some("다른 작품입니다 / Infinite Gacha / Another Title".into());
        assert_eq!(lib.group_results(&[ml.clone(), re.clone()]).len(), 2);
        re.original_title = None;
        for name in ["The Pick Me", "The Pick Me Up 2", "Pick Me Up Again"] {
            re.english_title = Some(name.into());
            assert_eq!(lib.group_results(&[ml.clone(), re.clone()]).len(), 2);
        }
    }

    #[test]
    fn translations_need_verification_and_keep_both_editions() {
        let a = title(
            "mangalib",
            "Разнорабочий Ким наслаждается жизнью с авто-охотой",
            "Laborer Kim Sucks Honey with Auto-Hunting",
        );
        let b = title(
            "remanga",
            "Ким-строитель кайфует благодаря автофарму",
            "Nogada Kim, honey by automatic hunting",
        );
        let mut rows = [a, b];
        let mut lib = Library::default();
        let mut index = EditionIndex::default();
        assert!(index.candidates(&rows[..1]).is_empty());
        assert_eq!(index.candidates(&rows).len(), 2);
        assert_eq!(lib.group_catalog(&rows, &index).len(), 2);
        let original_name = original("노가다 김씨, 자동사냥으로 꿀 빱니다");
        index
            .names
            .insert(rows[0].id.clone(), original_name.clone());
        index.names.insert(rows[1].id.clone(), None);
        assert_eq!(lib.group_catalog(&rows, &index).len(), 2);
        index.names.insert(
            rows[1].id.clone(),
            original("노가다 김씨, 자동사냥으로 꿀 빱니다 2"),
        );
        assert_eq!(lib.group_catalog(&rows, &index).len(), 2);
        index
            .names
            .insert(rows[1].id.clone(), original_name.clone());
        assert!(index.candidates(&rows).is_empty());
        rows[0].year = None;
        let groups = lib.group_catalog(&rows, &index);
        assert_eq!(groups.len(), 1);
        let ids = groups[0].iter().map(|r| r.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids[0], rows[0].id);
        assert_eq!(lib.edition_plan(&ids[0], &ids).direct.len(), 2);
        assert!(lib.collection.works.is_empty());
        rows.reverse();
        assert_eq!(lib.group_catalog(&rows, &index)[0][0].id, rows[0].id);
        rows[1].year = Some(2021);
        assert_eq!(lib.group_catalog(&rows, &index).len(), 2);
        rows[1].year = None;
        rows[1].kind = Some(MangaKind::Novel);
        assert_eq!(lib.group_catalog(&rows, &index).len(), 2);
        rows[1].kind = Some(MangaKind::Manhwa);
        let mut third = rows[0].clone();
        third.id.external_id = "conflict".into();
        index.names.insert(third.id.clone(), original_name);
        assert_eq!(
            lib.group_catalog(&[rows[0].clone(), rows[1].clone(), third], &index)
                .len(),
            3
        );
        lib.work_mut(&rows[0]).excluded.push(rows[1].id.clone());
        assert_eq!(lib.group_catalog(&rows, &index).len(), 2);
    }
    #[test]
    fn a_third_source_can_share_the_localized_title_in_any_order() {
        let a = title("remanga", "Ким-строитель", "Nogada Kim");
        let mut b = title("mangabuff", "Ким-строитель", "");
        b.english_title = None;
        let c = title("mangalib", "Разнорабочий Ким", "Laborer Kim");
        let mut index = EditionIndex::default();
        for row in [&a, &c] {
            index.names.insert(
                row.id.clone(),
                original("노가다 김씨, 자동사냥으로 꿀 빱니다"),
            );
        }
        let mut lib = Library::default();
        for order in [
            [&a, &b, &c],
            [&a, &c, &b],
            [&b, &a, &c],
            [&b, &c, &a],
            [&c, &a, &b],
            [&c, &b, &a],
        ] {
            let rows = order.map(Clone::clone);
            let groups = lib.group_catalog(&rows, &index);
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0][0].id, rows[0].id);
            assert_eq!(groups[0].len(), 3);
        }
        lib.work_mut(&b).excluded.push(c.id.clone());
        assert_eq!(lib.group_catalog(&[b, a, c], &index).len(), 2);
    }

    #[test]
    fn no_lookup_for_weak_overlap_or_incompatible_formats() {
        let index = EditionIndex::default();
        let a = title("mangalib", "Легенда Кима", "Legend of Kim");
        let mut b = title("remanga", "Герой Ким", "Hero Kim");
        assert!(index.candidates(&[a.clone(), b.clone()]).is_empty());
        b.english_title = Some("The Legend of Hero Kim".into());
        b.kind = Some(MangaKind::Novel);
        assert!(index.candidates(&[a, b]).is_empty());
    }
}
