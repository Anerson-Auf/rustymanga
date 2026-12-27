use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(super) struct ApiResponse<T> {
    pub data: T,
}

#[derive(Debug, Deserialize)]
pub(super) struct RestrictedView {
    pub is_open: Option<bool>,
    pub expired_at: Option<String>,
    pub price: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibBranch {
    pub expired_type: Option<u32>,
    pub restricted_view: Option<RestrictedView>,
    pub branch_id: Option<u64>,
    #[serde(default)]
    pub teams: Vec<MangaLibTag>,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibChapter {
    pub id: u64,
    pub number: String,
    pub name: Option<String>,
    pub volume: Option<String>,
    pub branches: Vec<MangaLibBranch>,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibItemsCount {
    pub uploaded: u64,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibSummary {
    pub content: Vec<SummaryNode>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SummaryNode {
    pub r#type: String,
    pub text: Option<String>,

    #[serde(default)]
    pub content: Vec<SummaryNode>,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibCover {
    pub default: String,
}

#[derive(Debug, Deserialize)]
pub struct MangaLibType {
    pub label: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibGenre {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibTag {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct Contributor {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct MangaLibInfo {
    pub status: Option<MangaLibType>,
    pub authors: Option<Vec<Contributor>>,
    pub artists: Option<Vec<Contributor>>,
    pub publisher: Option<Vec<Contributor>>,
    pub teams: Option<Vec<Contributor>>,
    pub name: String,
    pub rus_name: Option<String>,
    pub eng_name: Option<String>,
    pub slug_url: String,
    pub cover: MangaLibCover,
    pub r#type: MangaLibType,
    pub summary: Option<MangaLibSummary>,

    #[serde(default)]
    pub genres: Vec<MangaLibGenre>,

    #[serde(default)]
    pub tags: Vec<MangaLibTag>,

    pub items_count: Option<MangaLibItemsCount>,
}

#[derive(Debug, Deserialize)]
pub struct MangaLibChapterContent {
    pub id: u64,
    pub branch_id: Option<u64>,
    pub pages: Vec<MangaLibPage>,
}

#[derive(Debug, Deserialize)]
pub struct MangaLibPage {
    pub id: u64,
    pub slug: u32,
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct MangaLibSearchResponse {
    pub data: Vec<MangaLibSearchItem>,
    pub meta: MangaLibSearchMeta,
}

#[derive(Debug, Deserialize)]
pub struct MangaLibSearchMeta {
    pub current_page: u32,
    pub has_next_page: bool,
}

#[derive(Debug, Deserialize)]
pub struct MangaLibSearchItem {
    pub last_item_at: Option<String>,
    pub rating: Option<SearchRating>,
    #[serde(rename = "releaseDateString")]
    pub released: Option<String>,
    pub id: u64,
    pub name: String,
    pub rus_name: Option<String>,
    pub eng_name: Option<String>,
    pub slug_url: String,
    pub cover: Option<MangaLibSearchCover>,
    pub r#type: Option<MangaLibType>,
}

#[derive(Debug, Deserialize)]
pub struct SearchRating {
    #[serde(rename = "averageFormated")]
    pub average: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct MangaLibSearchCover {
    pub thumbnail: Option<String>,
    pub default: Option<String>,
}
