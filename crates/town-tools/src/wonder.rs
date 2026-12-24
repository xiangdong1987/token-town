//! 岛上奇观（docs/superpowers/specs/2026-12-23-island-wonders-design.md §8）的指南与本地自查。
//!
//! 校验和效果图都用 `town-assets` 的实现，与服务端是同一份代码；权威校验仍在 town-server。

use base64::Engine as _;
use town_assets::{Cell, WonderReport};

use crate::tools::LENIENT_BASE64;

/// 图集文件上限编码成 base64（带填充）的最大长度；更长的输入不可能合法，不解码直接拒绝。
const MAX_BASE64_LEN: usize = town_assets::WONDER_MAX_FILE_BYTES.div_ceil(3) * 4;

/// 给 AI 的奇观指南，`{{PALETTE}}` 换成 16 个色值。
pub fn guide_text() -> String {
    include_str!("wonder_guide.md").replace("{{PALETTE}}", &crate::tools::palette_list())
}

/// 本地自查的结果。
pub struct Checked {
    /// 解码后的图集字节。
    pub png: Vec<u8>,
    pub report: WonderReport,
}

/// 图集参数本身不可用（太大或不是 base64），没法给出校验报告。
#[derive(Debug, PartialEq, Eq)]
pub struct InputError {
    pub code: &'static str,
    pub message: &'static str,
}

/// 解码 `pngBase64` 并按奇观规则校验。纯本地计算。
pub fn check(
    png_base64: &str,
    pieces: u32,
    piece_height: u32,
    cells: &[Cell],
) -> Result<Checked, InputError> {
    const TOO_LARGE: InputError = InputError {
        code: "ASSET_TOO_LARGE",
        message: "图集超过 64 KiB（解码后）；请减少块数或让大面积用同一种颜色后重新导出",
    };
    // 去掉所有空白：GNU `base64` 默认每 76 列换行，服务器也接受换行。
    let mut encoded = png_base64.to_owned();
    encoded.retain(|c| !c.is_ascii_whitespace());
    if encoded.len() > MAX_BASE64_LEN {
        return Err(TOO_LARGE);
    }
    let png = LENIENT_BASE64.decode(&encoded).map_err(|_| InputError {
        code: "INVALID_ASSET_INPUT",
        message: "pngBase64 不是合法的 base64 编码（用标准字母表，不要带 data: 前缀）",
    })?;
    if png.len() > town_assets::WONDER_MAX_FILE_BYTES {
        return Err(TOO_LARGE);
    }
    let report = town_assets::validate_wonder(&png, pieces, piece_height, cells);
    Ok(Checked { png, report })
}
