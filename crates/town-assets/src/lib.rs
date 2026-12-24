//! Token Town 玩家贡献素材的校验规则。
//!
//! 图片规则（`validate`）是纯函数：输入 PNG 字节，输出逐条规则的检查结果。
//! 说明文件与 `contrib/` 目录检查（`load`、`check_all`）会读文件、调用 `git`，但不联网。

mod catalog;
mod git;
mod meta;
mod palette;
pub mod preview;
mod rules;
pub mod wonder;
mod wonder_preview;

pub use catalog::{
    CheckOptions, CheckResult, Entry, check_all, check_asset, id_finding, load, load_checked,
    results_to_json,
};
pub use meta::{License, Meta, parse_meta};
pub use palette::PALETTE;
pub use rules::{Finding, Image, Report, decode, validate};
pub use wonder::{
    Cell, WONDER_HEIGHTS, WONDER_MAX_CELLS, WONDER_MAX_FILE_BYTES, WONDER_MAX_PIECES,
    WONDER_PIECE_W, WonderReport, clean_atlas, validate_wonder,
};
pub use wonder_preview::render_wonder;

use std::str::FromStr;

/// 素材种类，决定画布尺寸与适用规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssetKind {
    Icon,
    Decor,
}

impl AssetKind {
    /// 画布尺寸（宽, 高）。
    pub fn size(self) -> (u32, u32) {
        match self {
            AssetKind::Icon => (32, 32),
            AssetKind::Decor => (32, 48),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AssetKind::Icon => "icon",
            AssetKind::Decor => "decor",
        }
    }
}

impl FromStr for AssetKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "icon" => Ok(AssetKind::Icon),
            "decor" => Ok(AssetKind::Decor),
            other => Err(format!("未知的素材种类「{other}」，只能是 icon 或 decor")),
        }
    }
}

/// 内置商品图标的名字（与 `town-core` 的 `Icon::ALL` 一致，由那边的测试守住）。贡献图标不能重名。
pub const RESERVED_ICON_IDS: &[&str] = &[
    "coffee",
    "tea",
    "cake",
    "bread",
    "flower",
    "gift",
    "apple",
    "pumpkin",
    "cherries",
    "mushroom",
    "croissant",
    "donut",
    "cookie",
    "pancakes",
    "honey",
    "jam",
    "milk",
    "juice",
    "lantern",
    "letter",
    "book",
    "sprout",
];

/// 内置建筑与装饰的名字（与 `town-core` 的 `Kind::ALL` 一致，由那边的测试守住）。贡献装饰不能重名。
pub const RESERVED_DECOR_IDS: &[&str] = &[
    "home",
    "tree",
    "shop",
    "windmill",
    "barn",
    "greenhouse",
    "clocktower",
    "well",
    "gazebo",
    "bench",
    "lamp",
    "planter",
    "desk",
    "studio",
    "fountain",
    "fruitstall",
    "mailbox",
    "maple",
    "signpost",
    "mushrooms",
    "lighthouse",
    "boathouse",
    "fishstall",
    "fishcrate",
    "lifebuoy",
    "launchpad",
];

/// 两种素材都不能用的 id：`c-unknown` 留给目录里已不存在的贡献装饰。
pub const RESERVED_UNKNOWN_ID: &str = "unknown";
