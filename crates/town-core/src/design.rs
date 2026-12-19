//! 岛主改造。铺装独立于原始地形，保留可建造性、寻路与海岸线。
use crate::{
    Kind,
    island::{IslandState, NAME_MAX_CHARS, clean_text},
    terrain::Tile,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Surface {
    Natural,
    Stone,
    Brick,
    Sand,
    Wood,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Tone {
    Original,
    Rose,
    Mint,
    Dusk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Target {
    Town,
    Shop,
    Product,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
#[ts(export)]
pub enum Edit {
    River {
        tiles: Vec<(u8, u8)>,
    },
    Rename {
        target: Target,
        name: String,
    },
    Pave {
        surface: Surface,
        tiles: Vec<(u8, u8)>,
    },
    Move {
        x: u8,
        y: u8,
        to: (u8, u8),
    },
    Paint {
        x: u8,
        y: u8,
        tone: Tone,
    },
    Remove {
        x: u8,
        y: u8,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Design {
    pub river_changes: BTreeSet<(u8, u8)>,
    pub town_name: Option<String>,
    pub paving: BTreeMap<String, Surface>,
    pub tones: BTreeMap<String, Tone>,
    pub renamed: BTreeMap<String, i64>,
}

impl IslandState {
    /// 提交和回放共用。每日额度由服务端锁岛后校验。
    pub fn redesign(&mut self, edit: &Edit) -> Result<(), &'static str> {
        let land = |x, y| self.terrain.tile(x, y) == Some(Tile::Grass);
        match edit {
            Edit::Rename { target, name } => {
                let name = clean_text(name, NAME_MAX_CHARS, false, "name")
                    .map_err(|_| "名称需为 1–24 个字符，不能含控制字符")?;
                let current = match target {
                    Target::Town => &mut self.design.town_name,
                    Target::Shop => {
                        &mut self
                            .buildings
                            .iter_mut()
                            .find(|b| b.kind == Kind::Shop)
                            .ok_or("还没开店")?
                            .name
                    }
                    Target::Product => {
                        let listing = self.listing.as_mut().ok_or("还没上架商品")?;
                        if listing.name == name {
                            return Err("名称没有变化");
                        }
                        listing.name = name;
                        return Ok(());
                    }
                };
                if current.as_ref() == Some(&name) {
                    return Err("名称没有变化");
                }
                *current = Some(name);
            }
            Edit::River { tiles } => {
                if tiles.is_empty()
                    || tiles.len() > 64
                    || tiles.iter().collect::<BTreeSet<_>>().len() != tiles.len()
                {
                    return Err("请选择 1–64 个不同地块");
                }
                for &(x, y) in tiles {
                    if !matches!(self.terrain.tile(x, y), Some(Tile::Grass | Tile::River)) {
                        return Err("外海不能改造");
                    }
                    if self.buildings.iter().any(|b| (b.x, b.y) == (x, y)) {
                        return Err("请先移走建筑");
                    }
                }
                for &(x, y) in tiles {
                    self.terrain.toggle_river(x, y);
                    if !self.design.river_changes.insert((x, y)) {
                        self.design.river_changes.remove(&(x, y));
                    }
                    self.design.paving.remove(&format!("{x},{y}"));
                }
            }
            Edit::Pave { surface, tiles } => {
                if tiles.is_empty() || tiles.len() > 64 || !tiles.iter().all(|&(x, y)| land(x, y)) {
                    return Err("每次请选择 1–64 格陆地");
                }
                for (x, y) in tiles {
                    let key = format!("{x},{y}");
                    if *surface == Surface::Natural {
                        self.design.paving.remove(&key);
                    } else {
                        self.design.paving.insert(key, *surface);
                    }
                }
            }
            Edit::Move { x, y, .. } | Edit::Paint { x, y, .. } | Edit::Remove { x, y } => {
                let i = self
                    .buildings
                    .iter()
                    .position(|b| (b.x, b.y) == (*x, *y))
                    .ok_or("请先选择已建成的建筑")?;
                let key = format!("{x},{y}");
                match edit {
                    Edit::Move { to: (u, v), .. } => {
                        if !land(*u, *v) || self.buildings.iter().any(|b| (b.x, b.y) == (*u, *v)) {
                            return Err("请选择空闲陆地");
                        }
                        self.buildings[i].x = *u;
                        self.buildings[i].y = *v;
                        if let Some(tone) = self.design.tones.remove(&key) {
                            self.design.tones.insert(format!("{u},{v}"), tone);
                        }
                    }
                    Edit::Paint { tone, .. } => {
                        if *tone == Tone::Original {
                            self.design.tones.remove(&key);
                        } else {
                            self.design.tones.insert(key, *tone);
                        }
                    }
                    Edit::Remove { .. } => {
                        if self.buildings[i].kind == Kind::Shop {
                            return Err("店铺保留商品和成交记录，只能搬迁或换色");
                        }
                        self.buildings.remove(i);
                        self.design.tones.remove(&key);
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }
}
