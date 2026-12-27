use domain::{
    Chapter, ChapterPage, Genre, MangaId, MangaInfo, MangaKind, SearchPage, SearchResult, SourceId,
    Tag, Translation,
};

use super::{api::MangaLibSource, dto::*};

impl From<MangaLibType> for MangaKind {
    fn from(value: MangaLibType) -> Self {
        match value.label.as_str() {
            "Манга" => Self::Manga,
            "Манхва" => Self::Manhwa,
            "Маньхуа" => Self::Manhua,
            "Новелла" => Self::Novel,
            _ => Self::Other(value.label),
        }
    }
}

impl From<MangaLibGenre> for Genre {
    fn from(value: MangaLibGenre) -> Self {
        Self { name: value.name }
    }
}

impl From<MangaLibTag> for Tag {
    fn from(value: MangaLibTag) -> Self {
        Self { name: value.name }
    }
}

impl From<MangaLibBranch> for Translation {
    fn from(value: MangaLibBranch) -> Self {
        Self {
            external_id: value.branch_id.map(|n| n.to_string()).unwrap_or_default(),
            team: value
                .teams
                .into_iter()
                .map(|t| t.name)
                .reduce(|a, b| format!("{a}, {b}")),
            access: match value.restricted_view {
                Some(view) if view.is_open == Some(true) => domain::Access::Open,
                Some(view)
                    if view.is_open == Some(false)
                        || value.expired_type.unwrap_or_default() != 0 =>
                {
                    // Early access chapters carry type 1, but their price is null in the list.
                    let paid = value.expired_type == Some(1)
                        || view
                            .price
                            .as_ref()
                            .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
                            .is_some_and(|price| price > 0.);
                    domain::Access::Closed {
                        paid,
                        opens_at: view.expired_at.as_deref().and_then(crate::dates::timestamp),
                    }
                }
                _ => domain::Access::Open,
            },
        }
    }
}

impl SummaryNode {
    fn write_text(&self, output: &mut String) {
        if let Some(text) = &self.text {
            output.push_str(text);
        }

        for node in &self.content {
            node.write_text(output);
        }

        if matches!(self.r#type.as_str(), "paragraph" | "hardBreak" | "heading") {
            output.push('\n');
        }
    }
}

impl MangaLibSummary {
    fn into_plain_text(self) -> String {
        let mut output = String::new();

        for node in &self.content {
            node.write_text(&mut output);
        }

        output.truncate(output.trim_end().len());
        output
    }
}

fn credits(
    groups: [(domain::manga::Role, Option<Vec<Contributor>>); 4],
) -> Vec<domain::manga::Credit> {
    use domain::manga::{Credit, Role};
    let mut list = Vec::<Credit>::new();
    for (role, people) in groups {
        for p in people.unwrap_or_default() {
            if p.name.trim().is_empty() {
                continue;
            }
            if role == Role::Artist
                && let Some(person) = list
                    .iter_mut()
                    .find(|c| c.id == p.id && c.role == Role::Author)
            {
                person.role = Role::AuthorArtist;
            } else {
                list.push(Credit {
                    role,
                    id: p.id,
                    name: p.name,
                });
            }
        }
    }
    list
}

impl From<MangaLibInfo> for MangaInfo {
    fn from(value: MangaLibInfo) -> Self {
        use domain::manga::Role;
        Self {
            id: MangaId {
                source: SourceId::new(MangaLibSource::SOURCE_ID),
                external_id: value.slug_url,
            },

            title: value.rus_name.unwrap_or_else(|| value.name.clone()),

            original_title: value.name,
            english_title: value.eng_name,
            cover_url: value.cover.default,
            kind: value.r#type.into(),

            description: value.summary.map(MangaLibSummary::into_plain_text),

            genres: value.genres.into_iter().map(Into::into).collect(),

            tags: value.tags.into_iter().map(Into::into).collect(),

            completed: value
                .status
                .is_some_and(|s| s.label.to_lowercase().starts_with("заверш")),
            credits: credits([
                (Role::Author, value.authors),
                (Role::Artist, value.artists),
                (Role::Publisher, value.publisher),
                (Role::Team, value.teams),
            ]),
            chapter_count: value.items_count.map(|count| count.uploaded),
        }
    }
}

impl MangaLibChapter {
    pub(super) fn into_domain(self, manga_id: MangaId) -> Chapter {
        Chapter {
            manga_id,
            external_id: self.id.to_string(),
            number: self.number,
            title: self.name,
            volume: self.volume,

            translations: self.branches.into_iter().map(Into::into).collect(),
        }
    }
}

impl MangaLibChapterContent {
    pub(crate) fn into_domain_pages(mut self) -> Vec<ChapterPage> {
        self.pages.sort_by_key(|page| page.slug);

        self.pages
            .into_iter()
            .enumerate()
            .map(|(index, page)| ChapterPage {
                index: index as u32,
                image_url: normalize_image_url(&page.url),
                width: page.width,
                height: page.height,
            })
            .collect()
    }
}
const IMAGE_CDN_URL: &str = "https://img3.cdnlibs.org";

fn normalize_image_url(path: &str) -> String {
    if path.starts_with("https://") || path.starts_with("http://") {
        return path.to_owned();
    }

    format!("{}/{}", IMAGE_CDN_URL, path.trim_start_matches('/'))
}

impl From<MangaLibSearchItem> for SearchResult {
    fn from(value: MangaLibSearchItem) -> Self {
        Self {
            id: MangaId {
                source: SourceId::new(MangaLibSource::SOURCE_ID),
                external_id: value.slug_url,
            },

            title: value
                .rus_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| value.name.clone()),

            original_title: Some(value.name),

            english_title: value.eng_name.filter(|name| !name.trim().is_empty()),

            cover_url: value
                .cover
                .and_then(|cover| cover.default.or(cover.thumbnail)),

            year: value.released.and_then(|date| date.get(..4)?.parse().ok()),
            rating: value
                .rating
                .and_then(|r| r.average)
                .filter(|s| s.parse::<f32>().is_ok_and(|n| n > 0.)),
            kind: value.r#type.map(Into::into),
        }
    }
}

impl From<MangaLibSearchResponse> for SearchPage {
    fn from(value: MangaLibSearchResponse) -> Self {
        Self {
            results: value.data.into_iter().map(Into::into).collect(),
            page: value.meta.current_page,
            has_next: value.meta.has_next_page,
        }
    }
}
