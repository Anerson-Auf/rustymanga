use crate::{MangaId, MangaKind};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SearchResult {
    pub id: MangaId,
    pub title: String,
    pub original_title: Option<String>,
    pub english_title: Option<String>,
    pub cover_url: Option<String>,
    pub year: Option<u32>,
    pub rating: Option<String>,
    pub kind: Option<MangaKind>,
}

#[derive(Debug, Clone)]
pub struct SearchPage {
    pub results: Vec<SearchResult>,
    pub page: u32,
    pub has_next: bool,
}
