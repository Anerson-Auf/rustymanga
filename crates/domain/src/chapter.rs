use crate::source::MangaId;

#[derive(Debug, Clone)]
pub struct Translation {
    pub team: Option<String>,
    pub locked: bool,
    pub external_id: String,
}

#[derive(Debug, Clone)]
pub struct Chapter {
    pub manga_id: MangaId,
    pub external_id: String,
    pub number: String,
    pub title: Option<String>,
    pub volume: Option<String>,
    pub translations: Vec<Translation>,
}
