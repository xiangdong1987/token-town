//! 岛上作品（P0 静态发布）：每岛一个展位，由当前第一栋程序员工作室（按 y、x 升序）承接。
//!
//! - AI 以 `artifact` 提案提交一份成品（png / markdown / html）与公开简介；提交时只校验、预演，
//!   不改展位。预览只有 `{x, y, bytes, previousTitle}`，不回显正文。
//! - 本人在网页确认时锁 提案行 → 岛 → 展位行，重验岛版本、展位版本、工作室，然后在同一事务里替换展品，
//!   展位版本 +1。撤展同样锁 岛 → 展位行。最后一栋工作室被拆时清空展品，版本 +1。
//! - 正文只存在于展位行与待确认提案里；提案一旦处理或过期即清掉正文（[`purge_drafts`]）。
//!   不写岛史、账本、快照，通知只带岛编号与岛版本。
//! - 交互作品（html）首版只存源码，网页只做转义预览，服务端从不以 HTML 响应作品。

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};

use crate::AppState;
use crate::agent::{Reader, Session};
use crate::auth::Player;
use crate::commands::{self, Changed};
use crate::error::{ApiError, ApiResult};

/// 单份 content（png 为解码后的文件，其余为 UTF-8）的字节上限。
pub const MAX_CONTENT_BYTES: usize = 64 * 1024;
/// PNG 宽高上限。
pub const MAX_PNG_SIDE: u32 = 512;
const TITLE_MAX_CHARS: usize = 40;
const DESCRIPTION_MAX_CHARS: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Png,
    Markdown,
    Html,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Markdown => "markdown",
            Format::Html => "html",
        }
    }
}

// ---------- 错误 ----------

fn invalid_text(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_TEXT", message)
}

fn too_large(message: impl Into<String>) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "ARTIFACT_TOO_LARGE",
        message,
    )
}

fn invalid_png(message: &str) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "INVALID_PNG",
        format!("不是有效的 PNG：{message}"),
    )
}

fn unsafe_content(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "ARTIFACT_UNSAFE", message)
}

/// 没有工作室：引导先建造，发布本身不收费，也不会代扣建造费。
pub fn studio_required() -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "STUDIO_REQUIRED",
        "岛上还没有程序员工作室：请先建一座工作室，再提交作品（发布免费，不会代扣建造费）",
    )
}

fn artifact_changed() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "ARTIFACT_CHANGED",
        "展位已有更新，请刷新后重试或让 AI 重新提案",
    )
}

fn state_changed() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "STATE_CHANGED",
        "岛上状态已变化，请让 AI 重新提案",
    )
}

fn not_owner(message: &str) -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "NOT_OWNER", message)
}

fn no_artifact() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "NO_ARTIFACT",
        "工作室目前没有展出的作品",
    )
}

// ---------- 内容校验（纯函数，提交与确认共用） ----------

/// 校验并规范化一份作品：标题、简介去首尾空白；PNG 去掉元数据等多余块后重新编码。
/// 返回文件字节数（PNG 为解码后大小）。规范化是幂等的。错误信息从不包含正文。
pub fn sanitize(
    title: &mut String,
    description: &mut String,
    format: Format,
    content: &mut String,
) -> ApiResult<usize> {
    *title = clean_title(title)?;
    *description = clean_description(description)?;
    if content.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_ARTIFACT",
            "作品内容为空",
        ));
    }
    if content.len()
        > if format == Format::Png {
            MAX_CONTENT_BYTES.div_ceil(3) * 4
        } else {
            MAX_CONTENT_BYTES
        }
    {
        return Err(too_large(format!(
            "作品内容最多 {} KiB",
            MAX_CONTENT_BYTES / 1024
        )));
    }
    match format {
        Format::Png => {
            let bytes = STANDARD
                .decode(content.as_bytes())
                .map_err(|_| invalid_png("content 需为不带前缀和换行的标准 base64"))?;
            if bytes.len() > MAX_CONTENT_BYTES {
                return Err(too_large("图片最多 64 KiB"));
            }
            let clean = clean_png(&bytes)?;
            *content = STANDARD.encode(&clean);
            Ok(clean.len())
        }
        Format::Markdown => {
            check_text(content)?;
            check_markdown(content)?;
            Ok(content.len())
        }
        Format::Html => {
            check_text(content)?;
            Ok(content.len())
        }
    }
}

fn clean_title(raw: &str) -> ApiResult<String> {
    let t = raw.trim();
    let n = t.chars().count();
    if n == 0 || n > TITLE_MAX_CHARS || t.chars().any(char::is_control) {
        return Err(invalid_text("标题需为 1–40 个字，且不含控制字符"));
    }
    Ok(t.to_owned())
}

fn clean_description(raw: &str) -> ApiResult<String> {
    let d = raw.trim();
    if d.chars().count() > DESCRIPTION_MAX_CHARS || d.chars().any(|c| c.is_control() && c != '\n') {
        return Err(invalid_text("简介最多 160 个字，除换行外不含控制字符"));
    }
    Ok(d.to_owned())
}

/// 文本作品不得含换行、回车、制表符以外的控制字符。
fn check_text(text: &str) -> ApiResult<()> {
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(unsafe_content("文本作品不能包含控制字符"));
    }
    Ok(())
}

/// Markdown 只收安全子集：不含原始 HTML（含自动链接 `<…>`）、不嵌图片等外部资源，
/// 链接只能是 http(s)、mailto、页内锚点或无协议的相对地址。
fn check_markdown(text: &str) -> ApiResult<()> {
    let b = text.as_bytes();
    for w in b.windows(2) {
        if w[0] == b'<' && (w[1].is_ascii_alphabetic() || matches!(w[1], b'/' | b'!' | b'?')) {
            return Err(unsafe_content("手记不能包含 HTML 标签"));
        }
        if w == b"![" {
            return Err(unsafe_content("手记不能嵌入图片或外部资源"));
        }
    }
    for marker in ["](", "]:"] {
        let mut rest = text;
        while let Some(i) = rest.find(marker) {
            rest = &rest[i + marker.len()..];
            if !safe_link(rest) {
                return Err(unsafe_content(
                    "手记里的链接只能是 http(s)、mailto 或相对地址",
                ));
            }
        }
    }
    Ok(())
}

/// 链接目标（取到空白或右括号为止）是否安全：http(s)、mailto 直接放行；
/// 其余（相对地址、锚点）不得含 `:`、`&`、`\`，防止实体或转义拼出其他协议。
fn safe_link(after: &str) -> bool {
    let target: String = after
        .trim_start()
        .trim_start_matches('<')
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != ')' && *c != '>')
        .collect::<String>()
        .to_ascii_lowercase();
    if ["http://", "https://", "mailto:"]
        .iter()
        .any(|p| target.starts_with(p))
    {
        return true;
    }
    !target.contains([':', '&', '\\'])
}

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// 保留的辅助块（只在 IDAT 之前）：透明度与基本色彩信息。其余（文本、EXIF、时间、ICC、动画等）一律去掉。
const KEEP_ANCILLARY: [&[u8; 4]; 3] = [b"tRNS", b"gAMA", b"sRGB"];

/// 逐块校验 PNG（签名、CRC、块顺序、IHDR 参数、宽高上限），返回去掉多余块后的文件。
/// 不解压像素数据：宽高已限制在 512×512 以内。
fn clean_png(data: &[u8]) -> ApiResult<Vec<u8>> {
    let rest = data
        .strip_prefix(&PNG_SIGNATURE)
        .ok_or_else(|| invalid_png("缺少 PNG 文件头"))?;
    let mut out = PNG_SIGNATURE.to_vec();
    let mut pos = 0usize;
    let (mut ihdr, mut plte, mut idat, mut idat_done, mut iend) =
        (false, false, false, false, false);
    let mut color_type = 0u8;
    while pos < rest.len() {
        if iend {
            return Err(invalid_png("IEND 之后还有数据"));
        }
        if rest.len() - pos < 12 {
            return Err(invalid_png("文件被截断"));
        }
        let len = u32::from_be_bytes(rest[pos..pos + 4].try_into().expect("4 字节")) as usize;
        if len > rest.len() - pos - 12 {
            return Err(invalid_png("文件被截断"));
        }
        let ty: [u8; 4] = rest[pos + 4..pos + 8].try_into().expect("4 字节");
        let body = &rest[pos + 8..pos + 8 + len];
        let crc = u32::from_be_bytes(
            rest[pos + 8 + len..pos + 12 + len]
                .try_into()
                .expect("4 字节"),
        );
        let raw = &rest[pos..pos + 12 + len];
        pos += 12 + len;
        if !ty.iter().all(u8::is_ascii_alphabetic) {
            return Err(invalid_png("块类型无效"));
        }
        if crc32(&raw[4..8 + len]) != crc {
            return Err(invalid_png("CRC 校验失败"));
        }
        if !ihdr && &ty != b"IHDR" {
            return Err(invalid_png("第一个块必须是 IHDR"));
        }
        if idat && &ty != b"IDAT" {
            idat_done = true;
        }
        match &ty {
            b"IHDR" => {
                if ihdr || len != 13 {
                    return Err(invalid_png("IHDR 无效"));
                }
                let width = u32::from_be_bytes(body[0..4].try_into().expect("4 字节"));
                let height = u32::from_be_bytes(body[4..8].try_into().expect("4 字节"));
                if width == 0 || height == 0 {
                    return Err(invalid_png("宽高为 0"));
                }
                if width > MAX_PNG_SIDE || height > MAX_PNG_SIDE {
                    return Err(too_large(format!(
                        "图片最大 {MAX_PNG_SIDE}×{MAX_PNG_SIDE} 像素"
                    )));
                }
                let (depth, color) = (body[8], body[9]);
                let depth_ok = match color {
                    0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
                    3 => matches!(depth, 1 | 2 | 4 | 8),
                    2 | 4 | 6 => matches!(depth, 8 | 16),
                    _ => false,
                };
                if !depth_ok || body[10] != 0 || body[11] != 0 || body[12] > 1 {
                    return Err(invalid_png("IHDR 参数无效"));
                }
                color_type = color;
                ihdr = true;
            }
            b"PLTE" => {
                if plte || idat || len == 0 || !len.is_multiple_of(3) || len > 256 * 3 {
                    return Err(invalid_png("PLTE 无效"));
                }
                plte = true;
            }
            b"IDAT" => {
                if idat_done {
                    return Err(invalid_png("IDAT 块不连续"));
                }
                idat = true;
            }
            b"IEND" => {
                if !idat || len != 0 {
                    return Err(invalid_png("IEND 无效"));
                }
                iend = true;
            }
            _ if ty[0].is_ascii_uppercase() => {
                return Err(invalid_png("含有不支持的关键块"));
            }
            _ if !idat && KEEP_ANCILLARY.contains(&&ty) => {}
            // 其余辅助块（元数据、动画帧等）丢弃。
            _ => continue,
        }
        out.extend_from_slice(raw);
    }
    if !iend {
        return Err(invalid_png("缺少 IEND"));
    }
    if color_type == 3 && !plte {
        return Err(invalid_png("调色板图片缺少 PLTE"));
    }
    // 结构及 CRC 正确仍可能缺像素。先去掉元数据，再按尺寸上限解码一帧。
    let decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(&out),
        png::Limits {
            bytes: 4 * 1024 * 1024,
        },
    );
    let mut reader = decoder
        .read_info()
        .map_err(|_| invalid_png("PNG 头信息无效"))?;
    let size = reader
        .output_buffer_size()
        .filter(|n| *n <= 512 * 512 * 8)
        .ok_or_else(|| invalid_png("像素数据超限"))?;
    reader
        .next_frame(&mut vec![0; size])
        .map_err(|_| invalid_png("PNG 像素数据损坏"))?;
    drop(reader);
    Ok(out)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

// ---------- 数据库 ----------

/// 当前第一栋工作室（按 y、x 升序）。
async fn first_studio(conn: &mut PgConnection, island_id: i64) -> ApiResult<Option<(i16, i16)>> {
    Ok(sqlx::query_as(
        "SELECT x, y FROM buildings WHERE island_id = $1 AND kind = 'studio' ORDER BY y, x LIMIT 1",
    )
    .bind(island_id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// 岛主与岛版本；lock 为真时锁岛行。
async fn island_row(
    conn: &mut PgConnection,
    world_id: i64,
    island_id: i64,
    lock: bool,
) -> ApiResult<(i64, i64)> {
    let sql = if lock {
        "SELECT owner_id, version FROM islands WHERE id = $1 AND world_id = $2 FOR UPDATE"
    } else {
        "SELECT owner_id, version FROM islands WHERE id = $1 AND world_id = $2"
    };
    sqlx::query_as(sql)
        .bind(island_id)
        .bind(world_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(ApiError::island_not_found)
}

/// 确保展位行存在并锁住，返回（版本, 是否有展品）。调用方须已锁岛行。
async fn lock_slot(conn: &mut PgConnection, island_id: i64) -> ApiResult<(i64, bool)> {
    sqlx::query("INSERT INTO island_artifacts (island_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(island_id)
        .execute(&mut *conn)
        .await?;
    Ok(sqlx::query_as(
        "SELECT revision, content IS NOT NULL FROM island_artifacts WHERE island_id = $1 FOR UPDATE",
    )
    .bind(island_id)
    .fetch_one(&mut *conn)
    .await?)
}

/// 清空展品并递增版本，返回新版本。调用方须已锁展位行。
async fn clear_slot(conn: &mut PgConnection, island_id: i64) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "UPDATE island_artifacts
         SET revision = revision + 1, title = NULL, description = NULL, format = NULL, content = NULL,
             updated_at = now()
         WHERE island_id = $1 RETURNING revision",
    )
    .bind(island_id)
    .fetch_one(&mut *conn)
    .await?)
}

/// 提案预演（不加锁、不写库）：本人的岛、有工作室、岛版本与展位版本一致。返回预览。
pub async fn preview(
    conn: &mut PgConnection,
    world_id: i64,
    player: &Player,
    island_id: i64,
    expected_version: i64,
    expected_revision: i64,
    bytes: usize,
) -> ApiResult<Value> {
    let (owner_id, version) = island_row(conn, world_id, island_id, false).await?;
    if owner_id != player.id {
        return Err(not_owner("只有岛主可以发布作品"));
    }
    let (x, y) = first_studio(conn, island_id)
        .await?
        .ok_or_else(studio_required)?;
    if version != expected_version {
        return Err(state_changed());
    }
    let current: Option<(i64, Option<String>)> =
        sqlx::query_as("SELECT revision, title FROM island_artifacts WHERE island_id = $1")
            .bind(island_id)
            .fetch_optional(&mut *conn)
            .await?;
    let (revision, previous_title) = current.unwrap_or((0, None));
    if revision != expected_revision {
        return Err(artifact_changed());
    }
    Ok(json!({ "x": x, "y": y, "bytes": bytes, "previousTitle": previous_title }))
}

/// 一份待发布的作品（来自已核对摘要的提案）。
pub struct Draft<'a> {
    pub island_id: i64,
    pub expected_version: i64,
    pub expected_revision: i64,
    pub title: &'a str,
    pub description: &'a str,
    pub format: Format,
    pub content: &'a str,
}

/// 确认发布：在调用方的事务（保存点）里锁 岛 → 展位行，重验后替换展品，展位版本 +1。
/// 返回的结果不含正文；Changed 给出岛的当前版本（岛版本不变），供提交后通知客户端重新拉取。
pub async fn publish(
    tx: &mut PgConnection,
    world_id: i64,
    player: &Player,
    draft: Draft<'_>,
) -> ApiResult<(Value, Changed)> {
    let (owner_id, version) = island_row(tx, world_id, draft.island_id, true).await?;
    if owner_id != player.id {
        return Err(not_owner("只有岛主可以发布作品"));
    }
    if version != draft.expected_version {
        return Err(state_changed());
    }
    let (x, y) = first_studio(tx, draft.island_id)
        .await?
        .ok_or_else(studio_required)?;
    let (revision, _) = lock_slot(tx, draft.island_id).await?;
    if revision != draft.expected_revision {
        return Err(artifact_changed());
    }
    // 提交时已规范化；这里再校验一次（幂等），存的就是校验过的内容。
    let mut title = draft.title.to_owned();
    let mut description = draft.description.to_owned();
    let mut content = draft.content.to_owned();
    let bytes = sanitize(&mut title, &mut description, draft.format, &mut content)?;
    let revision: i64 = sqlx::query_scalar(
        "UPDATE island_artifacts
         SET revision = revision + 1, title = $2, description = $3, format = $4, content = $5,
             updated_at = now()
         WHERE island_id = $1 RETURNING revision",
    )
    .bind(draft.island_id)
    .bind(&title)
    .bind(&description)
    .bind(draft.format.as_str())
    .bind(&content)
    .fetch_one(&mut *tx)
    .await?;
    Ok((
        json!({
            "islandId": draft.island_id,
            "revision": revision,
            "title": title,
            "format": draft.format,
            "bytes": bytes,
            "x": x,
            "y": y,
        }),
        vec![(draft.island_id, version)],
    ))
}

/// 拆除之后调用（岛行已锁）：岛上已没有工作室而展位有展品时清空展品并递增版本。
pub async fn clear_if_no_studio(conn: &mut PgConnection, island_id: i64) -> ApiResult<()> {
    if first_studio(conn, island_id).await?.is_some() {
        return Ok(());
    }
    let slot: Option<bool> = sqlx::query_scalar(
        "SELECT content IS NOT NULL FROM island_artifacts WHERE island_id = $1 FOR UPDATE",
    )
    .bind(island_id)
    .fetch_optional(&mut *conn)
    .await?;
    if slot == Some(true) {
        clear_slot(conn, island_id).await?;
    }
    Ok(())
}

/// 清掉已处理或已过期的作品提案里的正文（跳过正被确认 / 撤销锁住的行，下次再清）。
pub async fn purge_drafts(pool: &PgPool) -> sqlx::Result<u64> {
    Ok(sqlx::query(
        "UPDATE proposals SET payload = payload - 'content'
         WHERE id IN (SELECT id FROM proposals
                      WHERE (kind = 'artifact' OR kind = 'wonder') AND payload ? 'content'
                        AND (status <> 'pending' OR expires_at <= now())
                      FOR UPDATE SKIP LOCKED)",
    )
    .execute(pool)
    .await?
    .rows_affected())
}

// ---------- HTTP ----------

fn no_store(body: Value) -> Response {
    let mut res = Json(body).into_response();
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    res
}

type SlotRow = (
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i16>,
    Option<i16>,
);

/// `GET /api/v1/islands/{id}/artifact`：`{revision, artifact}`。同世界能看岛的调用者都可读，响应 no-store。
pub async fn get(
    State(state): State<AppState>,
    _: Reader,
    Path(id): Path<i64>,
) -> ApiResult<Response> {
    let row: Option<SlotRow> = sqlx::query_as(
        "SELECT COALESCE(a.revision, 0), a.title, a.description, a.format, a.content, s.x, s.y
         FROM islands i
         LEFT JOIN island_artifacts a ON a.island_id = i.id
         LEFT JOIN LATERAL (SELECT x, y FROM buildings b
                            WHERE b.island_id = i.id AND b.kind = 'studio'
                            ORDER BY y, x LIMIT 1) s ON true
         WHERE i.id = $1 AND i.world_id = $2",
    )
    .bind(id)
    .bind(state.world_id)
    .fetch_optional(&state.pool)
    .await?;
    let (revision, title, description, format, content, x, y) =
        row.ok_or_else(ApiError::island_not_found)?;
    let artifact = match (title, description, format, content, x, y) {
        (Some(title), Some(description), Some(format), Some(content), Some(x), Some(y)) => json!({
            "title": title,
            "description": description,
            "format": format,
            "content": content,
            "x": x,
            "y": y,
        }),
        // 没有展品，或（防御）没有工作室承接时都不展出。
        _ => Value::Null,
    };
    Ok(no_store(
        json!({ "revision": revision, "artifact": artifact }),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WithdrawBody {
    expected_revision: i64,
}

/// `POST /api/v1/islands/{id}/artifact/withdraw`：只限岛主本人会话，`{expectedRevision}`。
/// 撤展后展位为空、版本 +1，返回与 GET 相同的结构。
pub async fn withdraw(
    State(state): State<AppState>,
    Session(player): Session,
    Path(id): Path<i64>,
    Json(body): Json<WithdrawBody>,
) -> ApiResult<Response> {
    let mut tx = state.pool.begin().await?;
    let (owner_id, version) = island_row(&mut tx, state.world_id, id, true).await?;
    if owner_id != player.id {
        return Err(not_owner("只有岛主可以撤展"));
    }
    let (revision, has) = lock_slot(&mut tx, id).await?;
    if revision != body.expected_revision {
        return Err(artifact_changed());
    }
    if !has {
        return Err(no_artifact());
    }
    let revision = clear_slot(&mut tx, id).await?;
    tx.commit().await?;
    commands::notify_islands(&state, &vec![(id, version)]);
    Ok(no_store(json!({ "revision": revision, "artifact": null })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一张合法的 1×1 灰度 PNG，可在 IDAT 前插入额外的块。
    pub(crate) fn png(extra: &[(&[u8; 4], &[u8])], width: u32, height: u32) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], body: &[u8]) {
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let start = out.len();
            out.extend_from_slice(ty);
            out.extend_from_slice(body);
            let crc = crc32(&out[start..]);
            out.extend_from_slice(&crc.to_be_bytes());
        }
        let mut out = PNG_SIGNATURE.to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        for (ty, body) in extra {
            chunk(&mut out, ty, body);
        }
        // zlib 压缩的一行：滤波字节 0 + 像素 0。
        chunk(
            &mut out,
            b"IDAT",
            &[0x78, 0x9C, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01],
        );
        chunk(&mut out, b"IEND", &[]);
        out
    }

    fn check(format: Format, content: &str) -> ApiResult<(usize, String)> {
        let (mut t, mut d, mut c) = ("标题".to_owned(), String::new(), content.to_owned());
        sanitize(&mut t, &mut d, format, &mut c).map(|n| (n, c))
    }

    #[test]
    fn crc_matches_reference() {
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }

    #[test]
    fn png_is_validated_and_metadata_stripped() {
        let plain = png(&[], 1, 1);
        let (n, out) = check(Format::Png, &STANDARD.encode(&plain)).unwrap();
        assert_eq!(n, plain.len());
        assert_eq!(out, STANDARD.encode(&plain));

        let with_meta = png(
            &[(b"tEXt", b"Author\0secret"), (b"gAMA", &[0, 0, 0xB1, 0x8F])],
            1,
            1,
        );
        let (n, out) = check(Format::Png, &STANDARD.encode(&with_meta)).unwrap();
        let kept = STANDARD.decode(&out).unwrap();
        assert_eq!(n, kept.len());
        assert!(kept.windows(4).all(|w| w != b"tEXt"));
        assert!(kept.windows(4).any(|w| w == b"gAMA"));
        // 规范化是幂等的。
        assert_eq!(check(Format::Png, &out).unwrap().1, out);

        // 有正确 CRC 但只有一个像素的文件不能声称有两行。
        assert!(check(Format::Png, &STANDARD.encode(png(&[], 1, 2))).is_err());
        let padded = png(&[(b"tEXt", &vec![65; 50_000])], 1, 1);
        assert!(check(Format::Png, &STANDARD.encode(padded)).is_ok());
        let big = png(&[], 513, 1);
        assert_eq!(
            check(Format::Png, &STANDARD.encode(&big)).unwrap_err().code,
            "ARTIFACT_TOO_LARGE"
        );
        let mut bad_crc = plain.clone();
        let last = bad_crc.len() - 1;
        bad_crc[last] ^= 1;
        for bad in [
            STANDARD.encode(&bad_crc),
            STANDARD.encode(b"GIF89a fake"),
            STANDARD.encode(&plain[..plain.len() - 12]),
            STANDARD.encode([plain.as_slice(), b"trailing"].concat()),
            "not base64!!".to_owned(),
            format!("data:image/png;base64,{}", STANDARD.encode(&plain)),
        ] {
            assert_eq!(check(Format::Png, &bad).unwrap_err().code, "INVALID_PNG");
        }
        let unknown_critical = png(&[(b"ZZZZ", b"x")], 1, 1);
        assert_eq!(
            check(Format::Png, &STANDARD.encode(&unknown_critical))
                .unwrap_err()
                .code,
            "INVALID_PNG"
        );
    }

    #[test]
    fn markdown_safe_subset() {
        for ok in [
            "# 开发手记\n\n- 第一天\n- 第二天 a < b\n\n[主页](https://example.com) [锚点](#x)",
            "[注]: 说明\n\n**粗体** `code`",
            "metadata: 普通文本",
        ] {
            assert!(check(Format::Markdown, ok).is_ok(), "{ok}");
        }
        for bad in [
            "<script>alert(1)</script>",
            "hi <img src=x onerror=alert(1)>",
            "<!-- c -->",
            "</div>",
            "![猫](https://example.com/cat.png)",
            "[点我](javascript:alert(1))",
            "[点我]( JavaScript:alert(1))",
            "[x]: data:text/html,hi",
            "[x](&#106;avascript:alert(1))",
            "<https://example.com>",
        ] {
            assert_eq!(
                check(Format::Markdown, bad).unwrap_err().code,
                "ARTIFACT_UNSAFE",
                "{bad}"
            );
        }
    }

    #[test]
    fn text_limits() {
        let html = "<!doctype html><script>alert(1)</script>";
        assert_eq!(check(Format::Html, html).unwrap().0, html.len());
        assert_eq!(
            check(Format::Html, "a\u{0}b").unwrap_err().code,
            "ARTIFACT_UNSAFE"
        );
        assert_eq!(
            check(Format::Html, &"a".repeat(MAX_CONTENT_BYTES + 1))
                .unwrap_err()
                .code,
            "ARTIFACT_TOO_LARGE"
        );
        assert!(check(Format::Html, &"a".repeat(MAX_CONTENT_BYTES)).is_ok());
        assert_eq!(
            check(Format::Markdown, "").unwrap_err().code,
            "INVALID_ARTIFACT"
        );

        let (mut t, mut d, mut c) = (
            "  潮汐钓场 ".to_owned(),
            " 简介\n第二行 ".to_owned(),
            "x".to_owned(),
        );
        sanitize(&mut t, &mut d, Format::Markdown, &mut c).unwrap();
        assert_eq!((t.as_str(), d.as_str()), ("潮汐钓场", "简介\n第二行"));
        for (title, desc) in [
            ("", ""),
            ("   ", ""),
            (&*"字".repeat(41), ""),
            ("a\nb", ""),
            ("ok", &*"字".repeat(161)),
            ("ok", "a\u{7}b"),
        ] {
            let (mut t, mut d, mut c) = (title.to_owned(), desc.to_owned(), "x".to_owned());
            assert_eq!(
                sanitize(&mut t, &mut d, Format::Markdown, &mut c)
                    .unwrap_err()
                    .code,
                "INVALID_TEXT"
            );
        }
        let (mut t, mut d, mut c) = ("字".repeat(40), "字".repeat(160), "x".to_owned());
        assert!(sanitize(&mut t, &mut d, Format::Markdown, &mut c).is_ok());
    }
}
