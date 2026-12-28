use super::{Library, Status, Work, now};
use domain::{
    SearchResult, SourceId,
    manga::{Credit, Role},
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::HashSet};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Block {
    Resume,
    New,
    Stock,
    Similar,
    Authors,
    Teams,
    Later,
}
impl Block {
    const ALL: [Self; 7] = [
        Self::Resume,
        Self::New,
        Self::Stock,
        Self::Similar,
        Self::Authors,
        Self::Teams,
        Self::Later,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Resume => "Продолжить чтение",
            Self::New => "Новые главы",
            Self::Stock => "В запасе от 20 глав",
            Self::Similar => "Похожие на прочитанное",
            Self::Authors => "Новинки любимых авторов",
            Self::Teams => "Работы любимых переводчиков",
            Self::Later => "Давно не открывали",
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    order: Vec<Block>,
    hidden: Vec<Block>,
    pub following: Vec<(SourceId, Credit)>,
}
impl Preferences {
    pub fn blocks(&self) -> Vec<Block> {
        let mut out = Vec::new();
        for b in self.order.iter().copied().chain(Block::ALL) {
            if !out.contains(&b) {
                out.push(b);
            }
        }
        out
    }
    pub fn visible(&self, b: Block) -> bool {
        !self.hidden.contains(&b)
    }
    pub fn toggle(&mut self, b: Block) {
        if self.visible(b) {
            self.hidden.push(b)
        } else {
            self.hidden.retain(|v| *v != b);
        }
    }
    pub fn shift(&mut self, b: Block, step: isize) {
        let mut order = self.blocks();
        if let Some(i) = order.iter().position(|v| *v == b)
            && let Some(j) = i.checked_add_signed(step).filter(|j| *j < order.len())
        {
            order.swap(i, j);
            self.order = order;
        }
    }
    pub fn follows(&self, site: &SourceId, c: &Credit) -> bool {
        self.following
            .iter()
            .any(|(s, v)| s == site && c.id == v.id && c.role == v.role)
    }
    pub fn follow(&mut self, site: SourceId, c: Credit) {
        if self.follows(&site, &c) {
            self.following
                .retain(|(s, v)| *s != site || v.id != c.id || v.role != c.role);
        } else {
            self.following.push((site, c));
        }
    }
    pub fn credit_block(c: &Credit) -> Block {
        if c.role == Role::Team {
            Block::Teams
        } else {
            Block::Authors
        }
    }
}
impl Library {
    pub fn picks_for(&self, block: Block, external: &[(Block, SearchResult)]) -> Vec<SearchResult> {
        let mut rows = Vec::new();
        if matches!(
            block,
            Block::Resume | Block::New | Block::Stock | Block::Later
        ) {
            let reading: HashSet<_> = self.history.iter().map(|m| &m.id).collect();
            let mut list = self
                .collection
                .works
                .iter()
                .filter(|w| {
                    !w.waiting()
                        && self.filters.allows(w.item.kind.as_ref())
                        && match block {
                            Block::Resume => {
                                w.status == Status::Reading
                                    && w.ids().any(|id| reading.contains(id))
                            }
                            Block::New => w.watch && !w.fresh.is_empty(),
                            Block::Stock => {
                                w.unread >= 20
                                    && !matches!(w.status, Status::Finished | Status::Dropped)
                            }
                            Block::Later => {
                                w.status == Status::Reading
                                    && w.last_read > 0
                                    && now().saturating_sub(w.last_read) > 604800
                            }
                            _ => false,
                        }
                })
                .collect::<Vec<_>>();
            list.sort_by_key(|w| {
                Reverse(match block {
                    Block::New => w.updated,
                    Block::Stock => w.unread as u64,
                    Block::Later => u64::MAX - w.last_read,
                    _ => w.last_read,
                })
            });
            rows.extend(list.into_iter().map(|w| w.item.clone()));
        } else {
            let matches = external
                .iter()
                .filter(|(b, item)| {
                    *b == block
                        && !self.dismissed(item)
                        && self.filters.allows(item.kind.as_ref())
                        && self.work(&item.id).is_none_or(Work::rating_only)
                })
                .map(|(_, item)| item.clone())
                .collect::<Vec<_>>();
            for group in self.group_results(&matches) {
                rows.push(group[0].clone());
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_order_hidden_sections_and_credit_ids() {
        let mut p = Preferences::default();
        p.shift(Block::New, -1);
        p.shift(Block::New, -1);
        p.toggle(Block::Stock);
        let id = SourceId::new("mangalib");
        let mut credit = Credit {
            role: Role::Team,
            id: 17,
            name: "Команда".into(),
        };
        p.follow(id.clone(), credit.clone());
        let mut saved: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(saved.blocks()[0], Block::New);
        assert!(!saved.visible(Block::Stock));
        credit.name = "Другое имя".into();
        assert!(saved.follows(&id, &credit));
        saved.follow(id, credit);
        assert!(saved.following.is_empty());
    }
}
