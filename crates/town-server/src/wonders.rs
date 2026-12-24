//! 岛上奇观（docs/superpowers/specs/2026-12-23-island-wonders-design.md）：开关与提案内容的清洗。
//!
//! 图集的校验与重新编码用 `town-assets`，与 AI 本地自查是同一份代码。错误信息从不包含图集内容。

use axum::http::StatusCode;
use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use serde_json::json;
use town_core::wonder::Cell;

use crate::error::{ApiError, ApiResult};

const TITLE_MAX_CHARS: usize = 24;
const DESCRIPTION_MAX_CHARS: usize = 160;
const MODEL_MAX_CHARS: usize = 40;
/// 标准字母表，有没有 `=` 填充都接受。
const LENIENT_BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// 清洗过的奇观提案内容。
pub struct Draft {
    pub island_id: i64,
    pub title: String,
    pub description: String,
    pub model: String,
    pub pieces: u32,
    #[expect(dead_code, reason = "预演用不到，建成奇观写库时读")]
    pub piece_height: u32,
    /// 服务器重新编码过的 PNG。
    pub atlas: Vec<u8>,
    pub cells: Vec<Cell>,
    pub replaces: Option<i64>,
}

/// 开关没开：不接受新的奇观提案。
pub fn closed() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "WONDERS_CLOSED",
        "这个小镇还没有开放奇观",
    )
}

fn invalid_wonder(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_WONDER", message)
}

/// 去首尾空白后限长、拒绝控制字符；`newlines` 为真时允许换行。
fn clean(raw: &str, min: usize, max: usize, newlines: bool, message: &str) -> ApiResult<String> {
    let t = raw.trim();
    let n = t.chars().count();
    if n < min
        || n > max
        || t.chars()
            .any(|c| c.is_control() && !(newlines && c == '\n'))
    {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_TEXT",
            message,
        ));
    }
    Ok(t.to_owned())
}

/// 清洗文字、解码 base64、校验并重新编码图集。
#[allow(clippy::too_many_arguments)]
pub fn sanitize(
    island_id: i64,
    title: &str,
    description: &str,
    model: &str,
    pieces: u32,
    piece_height: u32,
    content: &str,
    cells: &[Cell],
    replaces: Option<i64>,
) -> ApiResult<Draft> {
    let title = clean(
        title,
        1,
        TITLE_MAX_CHARS,
        false,
        "标题需为 1–24 个字，且不含控制字符",
    )?;
    let description = clean(
        description,
        0,
        DESCRIPTION_MAX_CHARS,
        true,
        "简介最多 160 个字，除换行外不含控制字符",
    )?;
    let model = clean(
        model,
        0,
        MODEL_MAX_CHARS,
        false,
        "model 最多 40 个字，且不含控制字符",
    )?;
    let content = content.trim();
    if content.starts_with("data:") {
        return Err(invalid_wonder("content 只要 base64 本体，不要 data: 前缀"));
    }
    let encoded: String = content
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .collect();
    let png = LENIENT_BASE64
        .decode(encoded)
        .map_err(|_| invalid_wonder("content 不是合法的 base64 编码（用标准字母表）"))?;
    let atlas =
        town_assets::clean_atlas(&png, pieces, piece_height, cells).map_err(|report| ApiError {
            extra: Some(json!({ "report": report.to_json() })),
            ..invalid_wonder("奇观图集校验没有通过，见 report")
        })?;
    Ok(Draft {
        island_id,
        title,
        description,
        model,
        pieces,
        piece_height,
        atlas,
        cells: cells.to_vec(),
        replaces,
    })
}
