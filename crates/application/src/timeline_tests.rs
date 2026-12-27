use super::*;
use crate::{catalog::FacetFilter, ports::SourceResult};
use domain::*;

fn condition(kind: FacetKind, name: &str, excluded: bool) -> FacetFilter {
    FacetFilter {
        facet: Facet {
            kind,
            name: name.into(),
        },
        excluded,
    }
}
#[test]
fn strict_and_flexible() {
    let genre = condition(FacetKind::Genre, "Боевик", false);
    let tag = condition(FacetKind::Tag, "ГГ имба", false);
    let mut q = Query {
        facets: vec![genre.clone(), tag.clone()],
        ..Default::default()
    };
    let terms = vec![tag.facet.clone()];
    assert!(project(&q, &terms, false).is_none());
    assert!(project(&q, &[], true).is_none());
    let (projected, skip) = project(&q, &terms, true).unwrap();
    assert_eq!(skip, ["Боевик"]);
    assert_eq!(projected.facets, [tag.clone()]);
    q.facets.push(condition(FacetKind::Genre, "Экшен", false));
    assert!(!matches_terms(&q, |f| f.name != "Экшен"));
    q.any_genre = true;
    assert!(matches_terms(&q, |f| f.name != "Экшен"));
    assert!(!matches_terms(&q, |f| f.kind == FacetKind::Genre));
    q.facets.push(condition(FacetKind::Genre, "Ужасы", true));
    assert!(project(&q, &terms, true).is_none());
    assert!(!matches_terms(&q, |_| true));
}

#[test]
fn legacy_query_keeps_exclusions_and_genres_separate() {
    let q = Query::parse("test #ГГ имба #Боевик #-Ужасы");
    let terms = vec![
        condition(FacetKind::Tag, "ГГ имба", false).facet,
        condition(FacetKind::Genre, "Ужасы", true).facet,
    ];
    assert!(project(&q, &terms, false).is_none());
    let (plan, skipped) = project(&q, &terms, true).unwrap();
    assert_eq!(plan.title, "test");
    assert_eq!(skipped, ["Боевик"]);
    assert!(plan.include.is_empty() && plan.exclude.is_empty());
    assert!(plan.facets[1].excluded);
    assert!(project(&q, &terms[..1], true).is_none());
}
struct Mock(&'static str, Vec<Vec<i64>>);
#[async_trait::async_trait]
impl MangaSource for Mock {
    fn id(&self) -> SourceId {
        SourceId::new(self.0)
    }
    fn supports_updates(&self) -> bool {
        true
    }
    async fn candidates(&self, _: &Query, _: &Filters, page: u32) -> SourceResult<Candidates> {
        let rows = self
            .1
            .get(page as usize - 1)
            .ok_or("down")?
            .iter()
            .map(|n| {
                (
                    SearchResult {
                        id: MangaId {
                            source: self.id(),
                            external_id: n.to_string(),
                        },
                        title: n.to_string(),
                        english_title: None,
                        original_title: None,
                        kind: None,
                        rating: None,
                        year: None,
                        cover_url: None,
                    },
                    Some(*n),
                )
            })
            .collect();
        Ok(Candidates {
            rows,
            more: (page as usize) < self.1.len(),
            verify: false,
        })
    }
    async fn search(&self, _: &str, _: u32) -> SourceResult<SearchPage> {
        unreachable!()
    }
    async fn get_info(&self, _: &str) -> SourceResult<MangaInfo> {
        unreachable!()
    }
    async fn get_chapters(&self, _: &str) -> SourceResult<Vec<Chapter>> {
        unreachable!()
    }
    async fn get_pages(&self, _: &Chapter, _: &Translation) -> SourceResult<Vec<ChapterPage>> {
        unreachable!()
    }
}
#[tokio::test]
async fn true_time_across_pages_even_with_sparse_source() {
    let mut reg = SourceRegistry::new();
    reg.register(Mock("mangalib", vec![vec![180], vec![180, 60, 55, 50]]));
    reg.register(Mock("remanga", vec![vec![], vec![], vec![], vec![120, 40]]));
    reg.register(Mock("down", vec![]));
    let mut feed = Feed::new(
        &reg,
        Query::default(),
        Filters {
            sort: Sort::Updated,
            hidden: vec![],
        },
        false,
    );
    let mut titles = vec![];
    for _ in 0..10 {
        let batch = feed.next(1).await;
        assert_eq!(batch.failed, ["down"]);
        titles.extend(batch.results.into_iter().map(|r| r.title));
        if !batch.more {
            break;
        }
    }
    assert_eq!(titles, ["180", "120", "60", "55", "50", "40"]);
}
