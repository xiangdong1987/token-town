//! 奇观：占多格的作品。规则层只认编号和占的格子，标题、作者、图片都不在这里。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::RuleError;
use crate::island::{ActionError, EventPayload, IslandState};
use crate::terrain::Tile;

/// 一件奇观最多占的格数。
pub const MAX_CELLS: usize = 128;
/// 一件奇观最多的图块种数。
pub const MAX_PIECES: u8 = 24;
/// 每座岛最多几件奇观。
pub const LIMIT: usize = 5;

/// 列, 行, 块号。
pub type Cell = (u8, u8, u8);

/// 不导出 TS 类型：网页用的是接口返回的形状，避免重名。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wonder {
    pub id: i64,
    pub cells: Vec<Cell>,
}

impl IslandState {
    pub fn wonder_at(&self, x: u8, y: u8) -> Option<&Wonder> {
        self.wonders
            .iter()
            .find(|w| w.cells.iter().any(|&(u, v, _)| (u, v) == (x, y)))
    }

    /// 这格有建筑或奇观。
    pub fn occupied(&self, x: u8, y: u8) -> bool {
        self.building_at(x, y).is_some() || self.wonder_at(x, y).is_some()
    }

    /// 成功时改动状态并返回要写的事件：有 replaces 时先 WonderRemoved 再 WonderPlaced。失败时状态不变。
    pub fn place_wonder(
        &mut self,
        id: i64,
        pieces: u8,
        cells: &[Cell],
        replaces: Option<i64>,
    ) -> Result<Vec<EventPayload>, ActionError> {
        let whole = |error| ActionError { index: None, error };
        // 在副本上先拆掉被替换的那件，全部检查通过才写回。
        let mut next = self.clone();
        let mut events = Vec::new();
        if let Some(old) = replaces {
            events.push(next.remove_wonder(old).map_err(whole)?);
        }
        let distinct: BTreeSet<_> = cells.iter().map(|&(x, y, _)| (x, y)).collect();
        if !(1..=MAX_PIECES).contains(&pieces)
            || !(1..=MAX_CELLS).contains(&cells.len())
            || distinct.len() != cells.len()
            || cells.iter().any(|&(_, _, piece)| piece >= pieces)
        {
            return Err(whole(RuleError::InvalidWonder));
        }
        if next.wonders.len() >= LIMIT {
            return Err(whole(RuleError::WonderLimit));
        }
        for (index, &(x, y, _)) in cells.iter().enumerate() {
            let error = match next.terrain.tile(x, y) {
                None => RuleError::OutOfBounds { x, y },
                Some(Tile::Grass) if next.occupied(x, y) => RuleError::Occupied { x, y },
                Some(Tile::Grass) => continue,
                Some(_) => RuleError::NotBuildable { x, y },
            };
            return Err(ActionError {
                index: Some(index),
                error,
            });
        }
        next.wonders.push(Wonder {
            id,
            cells: cells.to_vec(),
        });
        events.push(EventPayload::WonderPlaced {
            wonder_id: id,
            cells: cells.to_vec(),
        });
        *self = next;
        Ok(events)
    }

    pub fn remove_wonder(&mut self, id: i64) -> Result<EventPayload, RuleError> {
        let i = self
            .wonders
            .iter()
            .position(|w| w.id == id)
            .ok_or(RuleError::WonderNotFound)?;
        self.wonders.remove(i);
        Ok(EventPayload::WonderRemoved { wonder_id: id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{Edit, Surface};
    use crate::island::{Action, ActionError, EventPayload, IslandState, simulate};
    use crate::terrain::{SIZE, Terrain, Tile};
    use crate::{Kind, RuleError};

    fn island() -> IslandState {
        IslandState::new(Terrain::generate(20261218))
    }

    /// 前 n 个草地格。
    fn grass(st: &IslandState, n: usize) -> Vec<(u8, u8)> {
        let found: Vec<(u8, u8)> = (0..SIZE)
            .flat_map(|y| (0..SIZE).map(move |x| (x, y)))
            .filter(|&(x, y)| st.terrain.tile(x, y) == Some(Tile::Grass))
            .take(n)
            .collect();
        assert_eq!(found.len(), n);
        found
    }

    fn cell((x, y): (u8, u8)) -> Cell {
        (x, y, 0)
    }

    /// 摆满 5 件各占一格的奇观（编号 1–5），返回它们的格子和一个空草地格。
    fn five() -> (IslandState, Vec<(u8, u8)>, (u8, u8)) {
        let mut st = island();
        let g = grass(&st, 6);
        for (i, &at) in g[..5].iter().enumerate() {
            st.place_wonder(i as i64 + 1, 1, &[cell(at)], None).unwrap();
        }
        (st, g[..5].to_vec(), g[5])
    }

    fn err(index: Option<usize>, error: RuleError) -> ActionError {
        ActionError { index, error }
    }

    #[test]
    fn place_adds_wonder_and_returns_event() {
        let mut st = island();
        let g = grass(&st, 2);
        let cells = vec![(g[0].0, g[0].1, 0), (g[1].0, g[1].1, 1)];
        assert_eq!(
            st.place_wonder(7, 2, &cells, None).unwrap(),
            [EventPayload::WonderPlaced {
                wonder_id: 7,
                cells: cells.clone()
            }]
        );
        assert_eq!(st.wonder_at(g[1].0, g[1].1).map(|w| w.id), Some(7));
        assert!(st.occupied(g[0].0, g[0].1));
        assert_eq!(
            st.remove_wonder(7),
            Ok(EventPayload::WonderRemoved { wonder_id: 7 })
        );
        assert!(!st.occupied(g[0].0, g[0].1));
        assert_eq!(st.remove_wonder(7), Err(RuleError::WonderNotFound));
    }

    #[test]
    fn place_requires_free_grass_cells() {
        let mut st = island();
        let g = grass(&st, 3);
        let ok = cell(g[0]);
        assert_eq!(st.terrain.tile(0, 0), Some(Tile::Sea));
        let e = st.place_wonder(1, 1, &[ok, (0, 0, 0)], None).unwrap_err();
        assert_eq!(e, err(Some(1), RuleError::NotBuildable { x: 0, y: 0 }));

        let (x, y) = g[1];
        st = simulate(
            &st,
            100,
            &[Action::Build {
                kind: Kind::Tree,
                x,
                y,
                name: None,
                reference: None,
            }],
        )
        .unwrap()
        .state;
        let e = st.place_wonder(1, 1, &[ok, cell(g[1])], None).unwrap_err();
        assert_eq!(e, err(Some(1), RuleError::Occupied { x, y }));

        st.place_wonder(1, 1, &[cell(g[2])], None).unwrap();
        let e = st.place_wonder(2, 1, &[ok, cell(g[2])], None).unwrap_err();
        let (x, y) = g[2];
        assert_eq!(e, err(Some(1), RuleError::Occupied { x, y }));

        let e = st.place_wonder(2, 1, &[(40, 3, 0)], None).unwrap_err();
        assert_eq!(e, err(Some(0), RuleError::OutOfBounds { x: 40, y: 3 }));
    }

    #[test]
    fn place_rejects_empty_129_cells_duplicates_and_bad_piece() {
        let mut st = island();
        let g = grass(&st, MAX_CELLS + 1);
        let many: Vec<Cell> = g.iter().map(|&at| cell(at)).collect();
        let (x, y) = g[0];
        let invalid = err(None, RuleError::InvalidWonder);
        for (pieces, cells) in [
            (1, vec![]),
            (1, many.clone()),
            // 同一格即使块号不同也算重复。
            (2, vec![(x, y, 0), (x, y, 1)]),
            (2, vec![(x, y, 2)]),
            (0, vec![(x, y, 0)]),
            (MAX_PIECES + 1, vec![(x, y, 0)]),
        ] {
            assert_eq!(
                st.place_wonder(1, pieces, &cells, None),
                Err(invalid.clone()),
                "{pieces} {cells:?}"
            );
        }
        // 上限本身可以。
        st.place_wonder(1, MAX_PIECES, &many[..MAX_CELLS], None)
            .unwrap();
    }

    #[test]
    fn sixth_wonder_hits_limit() {
        let (mut st, _, free) = five();
        assert_eq!(
            st.place_wonder(6, 1, &[cell(free)], None),
            Err(err(None, RuleError::WonderLimit))
        );
    }

    #[test]
    fn replaces_frees_old_cells_and_the_limit_slot() {
        let (mut st, taken, free) = five();
        let cells = vec![cell(taken[2]), cell(free)];
        assert_eq!(
            st.place_wonder(6, 1, &cells, Some(3)).unwrap(),
            [
                EventPayload::WonderRemoved { wonder_id: 3 },
                EventPayload::WonderPlaced {
                    wonder_id: 6,
                    cells: cells.clone()
                },
            ]
        );
        let ids: Vec<i64> = st.wonders.iter().map(|w| w.id).collect();
        assert_eq!(ids, [1, 2, 4, 5, 6]);
    }

    #[test]
    fn replaces_missing_is_not_found() {
        let mut st = island();
        // 先查 replaces，再查格子。
        assert_eq!(
            st.place_wonder(2, 1, &[], Some(9)),
            Err(err(None, RuleError::WonderNotFound))
        );
    }

    #[test]
    fn failed_place_leaves_state_unchanged() {
        let (mut st, _, free) = five();
        let before = st.clone();
        let e = st
            .place_wonder(6, 1, &[cell(free), (0, 0, 0)], Some(3))
            .unwrap_err();
        assert_eq!(e.index, Some(1));
        assert_eq!(st, before);
    }

    #[test]
    fn build_on_wonder_cell_is_occupied() {
        let mut st = island();
        let (x, y) = grass(&st, 1)[0];
        st.place_wonder(1, 1, &[(x, y, 0)], None).unwrap();
        let e = simulate(
            &st,
            100,
            &[Action::Build {
                kind: Kind::Tree,
                x,
                y,
                name: None,
                reference: None,
            }],
        )
        .unwrap_err();
        assert_eq!(e, err(Some(0), RuleError::Occupied { x, y }));
    }

    #[test]
    fn move_onto_wonder_and_river_under_wonder_are_refused() {
        let mut st = island();
        let g = grass(&st, 2);
        let (x, y) = g[0];
        let (u, v) = g[1];
        st = simulate(
            &st,
            100,
            &[Action::Build {
                kind: Kind::Tree,
                x,
                y,
                name: None,
                reference: None,
            }],
        )
        .unwrap()
        .state;
        st.place_wonder(1, 1, &[(u, v, 0)], None).unwrap();
        let before = st.clone();
        assert_eq!(
            st.redesign(&Edit::Move { x, y, to: (u, v) }),
            Err("请选择空闲陆地")
        );
        assert_eq!(
            st.redesign(&Edit::River {
                tiles: vec![(u, v)]
            }),
            Err("请先移走建筑或奇观")
        );
        assert_eq!(st, before);
    }

    #[test]
    fn pave_under_wonder_is_allowed() {
        let mut st = island();
        let at = grass(&st, 1)[0];
        st.place_wonder(1, 1, &[cell(at)], None).unwrap();
        assert_eq!(
            st.redesign(&Edit::Pave {
                surface: Surface::Stone,
                tiles: vec![at]
            }),
            Ok(())
        );
    }
}
