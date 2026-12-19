//! 由种子确定性生成的 32 × 32 小岛地形。
//!
//! 只用整数运算和自带的 SplitMix64，保证不同平台、不同版本得到相同地形。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// 岛屿边长（格）。
pub const SIZE: u8 = 32;

/// 地块类型。只有草地可建造。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Tile {
    Sea,
    River,
    Grass,
}

impl Tile {
    const fn to_char(self) -> char {
        match self {
            Tile::Sea => '~',
            Tile::River => '=',
            Tile::Grass => '.',
        }
    }

    const fn from_char(c: char) -> Option<Self> {
        match c {
            '~' => Some(Tile::Sea),
            '=' => Some(Tile::River),
            '.' => Some(Tile::Grass),
            _ => None,
        }
    }
}

/// 一座岛的完整地形。首次生成后整体保存，不随规则升级重算。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terrain {
    tiles: Vec<Tile>,
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 返回 0..n 的整数。
    fn below(&mut self, n: u64) -> i32 {
        (self.next() % n) as i32
    }
}

impl Terrain {
    /// 由种子生成：圆形小岛，一条南北向蜿蜒的两格宽河流。
    pub fn generate(seed: u64) -> Self {
        let mut attempt = 0u64;
        loop {
            let t = Self::generate_once(seed.wrapping_add(attempt.wrapping_mul(0x1_0000_0001)));
            if t.has_riverside_strip() {
                return t;
            }
            attempt += 1;
        }
    }

    fn generate_once(seed: u64) -> Self {
        let mut rng = SplitMix64(seed);
        let n = SIZE as i32;
        let mut tiles = vec![Tile::Sea; (n * n) as usize];
        for y in 0..n {
            // 以半格为单位：海岸半径 13–14 格，逐行抖动
            let radius = 26 + rng.below(3);
            let dy = 2 * y - (n - 1);
            for x in 0..n {
                let dx = 2 * x - (n - 1);
                if dx * dx + dy * dy <= radius * radius {
                    tiles[(y * n + x) as usize] = Tile::Grass;
                }
            }
        }
        // 河流列限制在 14–20，岛西侧留出成片草地
        let mut river_x = 15 + rng.below(4);
        for y in 0..n {
            river_x = (river_x + rng.below(3) - 1).clamp(14, 19);
            for x in river_x..=river_x + 1 {
                let i = (y * n + x) as usize;
                if tiles[i] == Tile::Grass {
                    tiles[i] = Tile::River;
                }
            }
        }
        Terrain { tiles }
    }

    /// 坐标处的地块；越界为 None。
    pub fn tile(&self, x: u8, y: u8) -> Option<Tile> {
        if x >= SIZE || y >= SIZE {
            return None;
        }
        Some(self.tiles[y as usize * SIZE as usize + x as usize])
    }

    /// 仅反转岛内水陆。原始 terrain_v1 保持不变，供历史回放使用。
    pub fn toggle_river(&mut self, x: u8, y: u8) {
        let next = match self.tile(x, y) {
            Some(Tile::Grass) => Tile::River,
            Some(Tile::River) => Tile::Grass,
            _ => return,
        };
        self.tiles[usize::from(y) * usize::from(SIZE) + usize::from(x)] = next;
    }

    pub fn tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        self.tiles.iter().copied()
    }

    /// 是否存在紧挨河岸的一排三格草地。
    pub fn has_riverside_strip(&self) -> bool {
        let grass = |x: i32, y: i32| {
            (0..SIZE as i32).contains(&x) && self.tile(x as u8, y as u8) == Some(Tile::Grass)
        };
        let river = |x: i32, y: i32| {
            (0..SIZE as i32).contains(&x) && self.tile(x as u8, y as u8) == Some(Tile::River)
        };
        (0..SIZE as i32).any(|y| {
            (0..SIZE as i32 - 2)
                .any(|x| (x..x + 3).all(|cx| grass(cx, y)) && (river(x - 1, y) || river(x + 3, y)))
        })
    }

    /// 存储格式：32 行，每行 32 个字符（~ 海，= 河，. 草地）。
    pub fn to_text(&self) -> String {
        self.tiles
            .chunks(SIZE as usize)
            .map(|row| row.iter().map(|t| t.to_char()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let rows: Vec<&str> = text.lines().collect();
        if rows.len() != SIZE as usize {
            return None;
        }
        let mut tiles = Vec::with_capacity(SIZE as usize * SIZE as usize);
        for row in rows {
            let before = tiles.len();
            for c in row.chars() {
                tiles.push(Tile::from_char(c)?);
            }
            if tiles.len() - before != SIZE as usize {
                return None;
            }
        }
        Some(Terrain { tiles })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_gives_same_terrain() {
        assert_eq!(Terrain::generate(42), Terrain::generate(42));
        assert_ne!(Terrain::generate(42), Terrain::generate(43));
    }

    #[test]
    fn terrain_round_trips_through_text() {
        let t = Terrain::generate(7);
        let text = t.to_text();
        assert_eq!(text.lines().count(), SIZE as usize);
        assert_eq!(Terrain::from_text(&text), Some(t));
        assert_eq!(Terrain::from_text("bad"), None);
    }

    /// 技术方案 §2：首次生成要保证河岸附近至少三个相邻可用草格。
    /// 示例提案用的 (6,9)(7,9)(8,9) 也必须是草地。
    #[test]
    fn every_seed_has_riverside_grass_and_sample_plots() {
        for seed in 0..2000 {
            let t = Terrain::generate(seed);
            assert!(t.has_riverside_strip(), "seed {seed}");
            for x in 6..=8 {
                assert_eq!(t.tile(x, 9), Some(Tile::Grass), "seed {seed} x {x}");
            }
            assert!(t.tiles().any(|tile| tile == Tile::River), "seed {seed}");
        }
    }

    #[test]
    fn out_of_bounds_tile_is_none() {
        let t = Terrain::generate(1);
        assert_eq!(t.tile(32, 0), None);
        assert_eq!(t.tile(0, 32), None);
    }
}
