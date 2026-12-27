use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct ReMangaTitle {
    pub id: u64,
    pub dir: String,
    pub main_name: String,
    pub secondary_name: Option<String>,
    pub another_name: Option<String>,
    pub description: Option<String>,
    pub issue_year: Option<u32>,
    pub cover: Option<ReMangaCover>,

    #[serde(rename = "type")]
    pub manga_type: ReMangaNamedEntity,

    pub status: ReMangaNamedEntity,
    pub translate_status: ReMangaNamedEntity,
    pub age_limit: ReMangaNamedEntity,

    #[serde(default)]
    pub genres: Vec<ReMangaGenre>,

    #[serde(default)]
    pub categories: Vec<ReMangaGenre>,

    #[serde(default)]
    pub branches: Vec<ReMangaBranch>,

    pub first_chapter: Option<ReMangaFirstChapter>,
    pub avg_rating: Option<String>,
    pub count_chapters: u64,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaCover {
    pub low: Option<String>,
    pub mid: Option<String>,
    pub high: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaNamedEntity {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaGenre {
    pub id: u64,
    pub name: String,
    pub dir: String,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaBranch {
    pub id: u64,
    pub count_chapters: u64,
    pub total_votes: u64,
    pub new_chapter_date: Option<String>,

    #[serde(default)]
    pub publishers: Vec<ReMangaPublisher>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaPublisher {
    pub id: u64,
    pub name: String,
    pub dir: String,
    pub cover: Option<ReMangaCover>,
    pub tagline: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaFirstChapter {
    pub id: u64,
    pub tome: u32,
    pub chapter: String,
    pub branch_id: u64,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum PageLink {
    Number(u32),
    Url(String),
}

#[derive(Debug, Deserialize)]
pub struct ReMangaPage<T> {
    pub next: Option<PageLink>,
    pub previous: Option<PageLink>,
    pub results: Vec<T>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaChapter {
    pub id: u64,
    pub index: u64,
    pub tome: u32,
    pub chapter: String,
    pub name: Option<String>,
    pub price: Option<String>,
    pub score: u64,
    pub ticket_price: Option<u64>,
    pub purchase_type: u32,

    pub upload_date: String,
    pub pub_date: Option<String>,
    pub delay_pub_date: Option<String>,

    pub is_bought: bool,
    pub is_paid: bool,
    pub is_published: bool,

    #[serde(default)]
    pub publishers: Vec<ReMangaPublisher>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaChapterContent {
    pub id: u64,
    pub branch_id: u64,
    pub is_paid: bool,
    pub is_bought: bool,
    pub pages: Vec<Vec<ReMangaPageImage>>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaPageImage {
    pub id: u64,
    pub link: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaSearchResponse {
    pub meta: ReMangaSearchMeta,
    pub results: Vec<ReMangaSearchItem>,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaSearchMeta {
    pub total_items: u64,
    pub total_pages: u32,
    pub page: u32,
}

#[derive(Debug, Deserialize)]
pub struct ReMangaSearchItem {
    #[serde(default, deserialize_with = "rating")]
    pub avg_rating: Option<String>,
    pub issue_year: Option<u32>,
    pub id: u64,
    pub main_name: String,
    pub secondary_name: Option<String>,
    pub another_name: Option<String>,
    pub dir: String,
    pub cover: Option<ReMangaCover>,

    #[serde(rename = "type")]
    pub manga_type: Option<ReMangaNamedEntity>,
}

fn rating<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Some(s),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}
