use super::{Library, Status};
use crate::reader::Bookmark;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ShelfKind {
    Continue,
    Updates,
    Latest,
    Explore,
    Charts,
    Collections,
}
impl ShelfKind {
    pub const ALL: [Self; 6] = [
        Self::Continue,
        Self::Updates,
        Self::Latest,
        Self::Explore,
        Self::Charts,
        Self::Collections,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Continue => "Продолжить",
            Self::Updates => "Новое в моём списке",
            Self::Latest => "Свежие главы",
            Self::Explore => "Что почитать",
            Self::Charts => "В тренде и популярное",
            Self::Collections => "Коллекции",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HomeLayout {
    order: Vec<ShelfKind>,
    hidden: Vec<ShelfKind>,
}
impl HomeLayout {
    pub fn order(&self) -> Vec<ShelfKind> {
        let mut order = Vec::new();
        for kind in self.order.iter().copied().chain(ShelfKind::ALL) {
            if !order.contains(&kind) {
                order.push(kind);
            }
        }
        order
    }
    pub fn visible(&self, k: ShelfKind) -> bool {
        !self.hidden.contains(&k)
    }
    pub fn toggle(&mut self, k: ShelfKind) {
        if self.visible(k) {
            self.hidden.push(k)
        } else {
            self.hidden.retain(|v| *v != k)
        }
    }
    pub fn shift(&mut self, k: ShelfKind, delta: isize) {
        let mut order = self.order();
        if let Some(i) = order.iter().position(|v| *v == k)
            && let Some(j) = i.checked_add_signed(delta).filter(|j| *j < order.len())
        {
            order.swap(i, j);
            self.order = order;
        }
    }
}

impl Library {
    pub fn recent_reading(&self) -> impl Iterator<Item = &Bookmark> {
        self.history.iter().filter(|m| {
            !m.number.is_empty()
                && self.filters.allows(m.kind.as_ref())
                && self.work(&m.id).is_none_or(|w| {
                    !w.waiting() && matches!(w.status, Status::Reading | Status::None)
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_roundtrip_and_bounds() {
        use ShelfKind::*;
        let mut p = HomeLayout::default();
        p.shift(Continue, -1);
        p.shift(Updates, -1);
        p.toggle(Charts);
        let mut q: HomeLayout = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(q.order()[..2], [Updates, Continue]);
        assert!(!q.visible(Charts));
        q.toggle(Charts);
        assert!(q.visible(Charts));
        assert_eq!(q.order().len(), ShelfKind::ALL.len());
    }
}
