//! Token Town 玩家贡献素材的校验规则。
//!
//! 纯函数、不读文件、不联网：输入 PNG 字节，输出逐条规则的检查结果。

mod palette;
mod rules;

pub use palette::PALETTE;
pub use rules::{Finding, Image, Report, decode, validate};

use std::str::FromStr;

/// 素材种类，决定画布尺寸与适用规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
