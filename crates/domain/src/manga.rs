use crate::source::MangaId;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MangaKind {
    Manga,
    Manhwa,
    Manhua,
    Novel,
    Other(String),
}

#[derive(Debug, Clone)]
pub struct Genre {
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Tag {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Role {
    Author,
    Artist,
    AuthorArtist,
    Publisher,
    Team,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Author => "Автор",
            Self::Artist => "Художник",
            Self::AuthorArtist => "Автор и художник",
            Self::Publisher => "Издатель",
            Self::Team => "Перевод",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Credit {
    pub role: Role,
    pub id: u64,
    pub name: String,
}
#[derive(Debug, Clone)]
pub struct MangaInfo {
    pub id: MangaId,
    pub title: String,
    pub original_title: String,
    pub english_title: Option<String>,
    pub cover_url: String,
    pub kind: MangaKind,
    pub description: Option<String>,
    pub genres: Vec<Genre>,
    pub tags: Vec<Tag>,
    pub completed: bool,
    pub credits: Vec<Credit>,
    pub chapter_count: Option<u64>,
}
