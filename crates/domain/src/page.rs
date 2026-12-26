#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterPage {
    pub index: u32,
    pub image_url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}
