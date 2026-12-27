use domain::{
    Chapter, ChapterPage, Genre, MangaId, MangaInfo, MangaKind, SearchPage, SearchResult, SourceId,
    Tag, Translation,
};

use super::{api::ReMangaSource, dto::*};

impl ReMangaCover {
    pub fn best_quality(&self) -> Option<&str> {
        self.high
            .as_deref()
            .or(self.mid.as_deref())
            .or(self.low.as_deref())
    }
}

impl ReMangaTitle {
    pub fn cover_url(&self) -> Option<&str> {
        self.cover.as_ref().and_then(ReMangaCover::best_quality)
    }

    pub fn primary_branch_id(&self) -> Option<u64> {
        self.branches
            .iter()
            .max_by_key(|branch| branch.count_chapters)
            .map(|branch| branch.id)
    }
}

impl From<ReMangaNamedEntity> for MangaKind {
    fn from(value: ReMangaNamedEntity) -> Self {
        match value.name.as_str() {
            "Манга" => Self::Manga,
            "Манхва" => Self::Manhwa,
            "Маньхуа" => Self::Manhua,
            "Новелла" | "Ранобэ" => Self::Novel,
            _ => Self::Other(value.name),
        }
    }
}

impl From<ReMangaGenre> for Genre {
    fn from(value: ReMangaGenre) -> Self {
        Self { name: value.name }
    }
}

impl From<ReMangaGenre> for Tag {
    fn from(value: ReMangaGenre) -> Self {
        Self { name: value.name }
    }
}

impl From<ReMangaTitle> for MangaInfo {
    fn from(value: ReMangaTitle) -> Self {
        let cover_url = value
            .cover_url()
            .map(normalize_cover_url)
            .unwrap_or_default();

        Self {
            id: MangaId {
                source: SourceId::new(ReMangaSource::SOURCE_ID),
                external_id: value.dir,
            },

            original_title: value
                .another_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| value.main_name.clone()),

            title: value.main_name,
            english_title: value.secondary_name,

            cover_url,
            kind: value.manga_type.into(),

            description: value.description.map(|html| html_to_plain_text(&html)),

            genres: value.genres.into_iter().map(Into::into).collect(),

            tags: value.categories.into_iter().map(Into::into).collect(),

            completed: value.status.name.to_lowercase().starts_with("заверш")
                || value.status.name.to_lowercase().starts_with("закончен"),
            credits: vec![],
            chapter_count: Some(value.count_chapters),
        }
    }
}

impl ReMangaChapter {
    pub(super) fn into_domain(self, manga_id: MangaId, branch_id: u64) -> Chapter {
        Chapter {
            manga_id,
            external_id: self.id.to_string(),
            number: self.chapter,

            title: self.name.filter(|name| !name.trim().is_empty()),

            volume: Some(self.tome.to_string()),

            translations: vec![Translation {
                external_id: branch_id.to_string(),
                team: self
                    .publishers
                    .into_iter()
                    .map(|p| p.name)
                    .reduce(|a, b| format!("{a}, {b}")),
                access: if self.is_paid && !self.is_bought {
                    domain::Access::Closed {
                        paid: true,
                        opens_at: self.pub_date.as_deref().and_then(crate::dates::timestamp),
                    }
                } else {
                    domain::Access::Open
                },
            }],
        }
    }
}

impl ReMangaChapterContent {
    pub(crate) fn into_domain_pages(self) -> Vec<ChapterPage> {
        self.pages
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(index, page)| ChapterPage {
                index: index as u32,
                image_url: page.link,
                width: page.width,
                height: page.height,
            })
            .collect()
    }
}

fn html_to_plain_text(html: &str) -> String {
    html2text::from_read(html.as_bytes(), 4096)
        .unwrap_or_else(|_| html.to_owned())
        .trim()
        .to_owned()
}

impl From<ReMangaSearchItem> for SearchResult {
    fn from(value: ReMangaSearchItem) -> Self {
        Self {
            id: MangaId {
                source: SourceId::new(ReMangaSource::SOURCE_ID),
                external_id: value.dir,
            },

            title: value.main_name,

            original_title: value.another_name.filter(|name| !name.trim().is_empty()),

            english_title: value.secondary_name.filter(|name| !name.trim().is_empty()),

            cover_url: value
                .cover
                .and_then(|cover| cover.high.or(cover.mid).or(cover.low))
                .map(|path| normalize_cover_url(&path)),

            rating: value.avg_rating,
            year: value.issue_year,
            kind: value.manga_type.map(Into::into),
        }
    }
}

impl From<ReMangaSearchResponse> for SearchPage {
    fn from(value: ReMangaSearchResponse) -> Self {
        Self {
            results: value.results.into_iter().map(Into::into).collect(),
            page: value.meta.page,
            has_next: value.meta.page < value.meta.total_pages,
        }
    }
}

const COVER_BASE_URL: &str = "https://api.remanga.org";
fn normalize_cover_url(path: &str) -> String {
    if path.starts_with("https://") || path.starts_with("http://") {
        return path.to_owned();
    }

    format!("{}/{}", COVER_BASE_URL, path.trim_start_matches('/'))
}
