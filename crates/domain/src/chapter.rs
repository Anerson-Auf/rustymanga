use crate::source::MangaId;

#[derive(Debug, Clone)]
pub struct Translation {
    pub team: Option<String>,
    pub access: Access,
    pub external_id: String,
}

/// Access advertised by the chapter list, independent of a signed-in web session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Open,
    Closed { paid: bool, opens_at: Option<i64> },
}
impl Access {
    pub fn locked(self) -> bool {
        self != Self::Open
    }
    pub fn paid(self) -> bool {
        matches!(self, Self::Closed { paid: true, .. })
    }
    pub fn opens_at(self) -> Option<i64> {
        match self {
            Self::Open => None,
            Self::Closed { opens_at, .. } => opens_at,
        }
    }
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
