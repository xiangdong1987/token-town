//! 岛上奇观（docs/superpowers/specs/2026-12-23-island-wonders-design.md）：开关、提案内容的清洗与读取。
//!
//! 图集的校验与重新编码用 `town-assets`，与 AI 本地自查是同一份代码。错误信息从不包含图集内容。

use std::collections::HashMap;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use town_core::wonder::{Cell, Wonder};

use crate::AppState;
use crate::agent::Viewer;
use crate::content::HIDDEN_TEXT;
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

/// 拆除一件奇观：记下时间。被举报过、被下架过或复核过的，图集保留 7 天供运营查看，否则立刻删除。
///
/// 调用方须已锁住所在的岛：举报也先锁这座岛，这里才不会漏看刚提交的举报。
pub async fn retire(tx: &mut PgConnection, wonder_id: i64) -> ApiResult<()> {
    sqlx::query(
        "UPDATE wonders SET removed_at = now(), purge_after = CASE
             WHEN hidden_at IS NOT NULL OR reviewed_at IS NOT NULL
                  OR EXISTS (SELECT 1 FROM wonder_reports WHERE wonder_id = $1)
             THEN now() + interval '7 days' END
         WHERE id = $1",
    )
    .bind(wonder_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE wonders SET atlas = NULL WHERE id = $1 AND purge_after IS NULL")
        .bind(wonder_id)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// 删掉保留期已过的图集，返回行数。`main` 定期调用。
pub async fn purge_wonders(pool: &PgPool) -> sqlx::Result<u64> {
    let done = sqlx::query(
        "UPDATE wonders SET atlas = NULL WHERE removed_at IS NOT NULL AND purge_after <= now() AND atlas IS NOT NULL",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// 编号、标题、简介、model、块数、块高、是否已拆除、是否被下架、下架原因。
type ListRow = (
    i64,
    String,
    String,
    String,
    i16,
    i16,
    bool,
    bool,
    Option<String>,
);

/// 岛 JSON 的 `wonders`（不含图片）。有哪些、占哪些格取自 `standing`（当前或回放出的状态），
/// 其余取表里现在的值。被下架的（拆掉之后也一样）文字换成占位符；下架原因只给岛主。
pub async fn list_json(
    conn: &mut PgConnection,
    standing: &[Wonder],
    is_owner: bool,
) -> ApiResult<Vec<Value>> {
    let ids: Vec<i64> = standing.iter().map(|w| w.id).collect();
    let rows: Vec<ListRow> = sqlx::query_as(
        "SELECT id, title, description, model, pieces, piece_height,
                removed_at IS NOT NULL, hidden_at IS NOT NULL, hidden_reason
         FROM wonders WHERE id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut rows: HashMap<i64, ListRow> = rows.into_iter().map(|r| (r.0, r)).collect();
    Ok(standing
        .iter()
        .filter_map(|w| {
            let (id, title, description, model, pieces, height, removed, hidden, reason) =
                rows.remove(&w.id)?;
            let text = |t: String| if hidden { HIDDEN_TEXT.to_owned() } else { t };
            let state = match (removed, hidden) {
                (true, _) => "removed",
                (false, true) => "hidden",
                (false, false) => "live",
            };
            let mut out = json!({
                "id": id,
                "title": text(title),
                "description": text(description),
                "model": text(model),
                "pieces": pieces,
                "pieceHeight": height,
                "cells": w.cells,
                "state": state,
            });
            if is_owner && state == "hidden" {
                out["hiddenReason"] = json!(reason);
            }
            Some(out)
        })
        .collect())
}

/// 岛史事件引用的奇观编号（wonder_placed / wonder_removed）。
pub fn referenced_wonder(payload: &Value) -> Option<i64> {
    match payload.get("type")?.as_str()? {
        "wonder_placed" | "wonder_removed" => payload.get("wonder_id")?.as_i64(),
        _ => None,
    }
}

/// 一次查询取回一批奇观的可展示标题（只限本世界），按编号索引。
pub async fn load_titles(
    conn: &mut PgConnection,
    world_id: i64,
    ids: &[i64],
) -> ApiResult<HashMap<i64, String>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, CASE WHEN hidden_at IS NULL THEN title ELSE $3 END
         FROM wonders WHERE world_id = $1 AND id = ANY($2)",
    )
    .bind(world_id)
    .bind(ids)
    .bind(HIDDEN_TEXT)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().collect())
}

pub fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "WONDER_NOT_FOUND", "找不到这件奇观")
}

/// 图集，访客可读。只给还在岛上、没被下架的；每次都回源确认，下架和拆除立刻生效。
pub async fn atlas(
    State(state): State<AppState>,
    _: Viewer,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let png: Vec<u8> = sqlx::query_scalar(
        "SELECT atlas FROM wonders
         WHERE id = $1 AND world_id = $2
           AND removed_at IS NULL AND hidden_at IS NULL AND atlas IS NOT NULL",
    )
    .bind(id)
    .bind(state.world_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(not_found)?;
    // 图片建成后不会变，编号就是版本。
    let etag = format!("\"w{id}\"");
    let unchanged = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|sent| {
            sent.split(',')
                .map(str::trim)
                // 中间代理压缩时可能把标记改成弱标记。
                .any(|tag| tag.strip_prefix("W/").unwrap_or(tag) == etag)
        });
    let common = [
        (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
        (
            header::ETAG,
            HeaderValue::from_str(&etag).expect("只含数字和引号"),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
    ];
    Ok(if unchanged {
        (StatusCode::NOT_MODIFIED, common).into_response()
    } else {
        let kind = [(header::CONTENT_TYPE, HeaderValue::from_static("image/png"))];
        (common, kind, png).into_response()
    })
}
