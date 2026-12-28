mod editions;
pub use editions::EditionIndex;
pub(crate) use editions::compatible_format;

use domain::MangaKind;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Popular,
    Updated,
    Rating,
    Newest,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub sort: Sort,
    pub hidden: Vec<String>,
}
impl Filters {
    pub fn allows(&self, kind: Option<&MangaKind>) -> bool {
        self.hidden.is_empty()
            || kind.is_some_and(|k| !self.hidden.iter().any(|h| h == kind_label(k)))
    }
}
pub fn kind_label(k: &MangaKind) -> &str {
    match k {
        MangaKind::Manga => "Манга",
        MangaKind::Manhwa => "Манхва",
        MangaKind::Manhua => "Маньхуа",
        MangaKind::Novel => "Новелла",
        MangaKind::Other(s) => s,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FacetKind {
    Genre,
    Tag,
}

impl FacetKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Genre => "Жанр",
            Self::Tag => "Тег",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Facet {
    pub kind: FacetKind,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FacetFilter {
    pub facet: Facet,
    pub excluded: bool,
}

impl Facet {
    pub fn cycle(&self, selected: &mut Vec<FacetFilter>) {
        match selected.iter().position(|f| f.facet == *self) {
            None => selected.push(FacetFilter {
                facet: self.clone(),
                excluded: false,
            }),
            Some(i) if !selected[i].excluded => selected[i].excluded = true,
            Some(i) => {
                selected.remove(i);
            }
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Query {
    pub any_genre: bool,
    pub facets: Vec<FacetFilter>,
    pub credit: Option<(domain::SourceId, domain::manga::Credit)>,
    pub title: String,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}
impl Query {
    pub fn parse(raw: &str) -> Self {
        let text = raw.replace("-#", "#-");
        let mut terms = text.split('#');
        let mut query = Self {
            title: terms
                .next()
                .unwrap_or_default()
                .trim()
                .trim_end_matches(',')
                .trim()
                .to_owned(),
            ..Default::default()
        };
        for tag in terms.flat_map(|x| x.split(',')).map(str::trim) {
            let (out, tag) = match tag.strip_prefix('-') {
                Some(t) => (&mut query.exclude, t.trim()),
                None => (&mut query.include, tag),
            };
            if !tag.is_empty() && !out.iter().any(|s| s.eq_ignore_ascii_case(tag)) {
                out.push(tag.to_owned())
            }
        }
        query
    }
    pub fn plain_title(&self) -> bool {
        !self.title.is_empty()
            && self.facets.is_empty()
            && self.include.is_empty()
            && self.exclude.is_empty()
    }
}
pub fn suggestions<'a>(input: &str, names: &'a [String]) -> Vec<&'a str> {
    let Some((_, word)) = input.rsplit_once('#') else {
        return vec![];
    };
    let word = crate::reader::normalized(word.trim_start_matches('-'));
    let mut matches = names
        .iter()
        .map(String::as_str)
        .filter_map(|s| {
            let n = crate::reader::normalized(s);
            n.find(&word).map(|p| ((p, n.len()), s))
        })
        .collect::<Vec<_>>();
    matches.sort_by_key(|(key, _)| *key);
    matches.into_iter().take(10).map(|(_, s)| s).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_query() {
        let q = Query::parse("Странник #Магия, #школьная жизнь #-Ужасы -#сёнэн");
        assert_eq!(q.title, "Странник");
        assert_eq!(q.include, ["Магия", "школьная жизнь"]);
        assert_eq!(q.exclude, ["Ужасы", "сёнэн"]);
        assert_eq!(
            suggestions("#маг #-сен", &["Сёнэн".into(), "Боевик".into()]),
            ["Сёнэн"]
        );
    }
    #[test]
    fn same_name_different_categories_and_three_states() {
        let genre = Facet {
            kind: FacetKind::Genre,
            name: "Магия".into(),
        };
        let tag = Facet {
            kind: FacetKind::Tag,
            name: "Магия".into(),
        };
        let mut query = Query {
            title: "Тест".into(),
            ..Default::default()
        };
        genre.cycle(&mut query.facets);
        tag.cycle(&mut query.facets);
        assert!(!query.plain_title());
        assert_eq!(query.facets.len(), 2);
        tag.cycle(&mut query.facets);
        assert!(query.facets[1].excluded && !query.facets[0].excluded);
        tag.cycle(&mut query.facets);
        assert_eq!(query.facets.len(), 1);
        assert_eq!(query.facets[0].facet, genre);
    }
    #[test]
    fn hidden_types() {
        let f = Filters {
            hidden: vec!["Маньхуа".into()],
            ..Default::default()
        };
        assert!(!f.allows(Some(&MangaKind::Manhua)));
        assert!(!f.allows(None));
        assert!(f.allows(Some(&MangaKind::Manga)));
    }
}
