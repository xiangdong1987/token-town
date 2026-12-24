//! 玩家写下的文字（留言、手记）的读取与屏蔽。
//!
//! 凡是把正文返回给客户端的读路径（签名簿、岛史、以后的回放 / 摘要 / 镇志）都必须经过
//! [`content_text`]：状态不是 visible 时一律返回占位符，正文不出数据库。

use std::collections::HashMap;

use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};

use crate::error::ApiResult;
use crate::wonders;

/// 被岛主隐藏或被运营屏蔽的内容统一显示为这句话。
pub const HIDDEN_TEXT: &str = "（内容已隐藏）";

/// 按状态取可展示的正文：只有 visible 返回原文。
pub fn content_text(status: &str, body: &str) -> String {
    if status == "visible" {
        body.to_owned()
    } else {
        HIDDEN_TEXT.to_owned()
    }
}

/// 一条内容的对外形状：`{ id, kind, author, text, hidden }`。
pub fn content_json(id: i64, kind: &str, author: &str, status: &str, body: &str) -> Value {
    json!({
        "id": id,
        "kind": kind,
        "author": author,
        "text": content_text(status, body),
        "hidden": status != "visible",
    })
}

/// 事件载荷引用的内容编号（note_written / message_left）。
pub fn referenced_content(payload: &Value) -> Option<i64> {
    match payload.get("type")?.as_str()? {
        "note_written" | "message_left" => payload.get("content_id")?.as_i64(),
        _ => None,
    }
}

/// 一次查询取回一批内容（只限本世界），按编号索引。
pub async fn load_contents(
    conn: &mut PgConnection,
    world_id: i64,
    ids: &[i64],
) -> ApiResult<HashMap<i64, Value>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT c.id, c.kind, p.nickname, c.status, c.body FROM content c
         JOIN players p ON p.id = c.author_id
         WHERE c.world_id = $1 AND c.id = ANY($2)",
    )
    .bind(world_id)
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, kind, author, status, body)| {
            (id, content_json(id, &kind, &author, &status, &body))
        })
        .collect())
}

/// 岛史事件行：序号、发生时间、操作者昵称、载荷。
pub type EventRow = (i64, String, String, Value);

/// 把一页事件转成对外形状；note_written / message_left 附带 `content`，wonder_placed /
/// wonder_removed 的载荷附带 `title`（一页内容表、奇观表各只查一次）。
pub async fn render_events(
    conn: &mut PgConnection,
    world_id: i64,
    rows: Vec<EventRow>,
) -> ApiResult<Vec<Value>> {
    let ids: Vec<i64> = rows
        .iter()
        .filter_map(|(_, _, _, p)| referenced_content(p))
        .collect();
    let contents = load_contents(conn, world_id, &ids).await?;
    let wonder_ids: Vec<i64> = rows
        .iter()
        .filter_map(|(_, _, _, p)| wonders::referenced_wonder(p))
        .collect();
    let titles = wonders::load_titles(conn, world_id, &wonder_ids).await?;
    Ok(rows
        .into_iter()
        .map(|(seq, at, actor, payload)| {
            let mut event =
                json!({ "seq": seq, "occurredAt": at, "actor": actor, "payload": payload });
            if let Some(content) =
                referenced_content(&event["payload"]).and_then(|id| contents.get(&id))
            {
                event["content"] = content.clone();
            }
            if let Some(title) =
                wonders::referenced_wonder(&event["payload"]).and_then(|id| titles.get(&id))
            {
                event["payload"]["title"] = json!(title);
            }
            event
        })
        .collect())
}

/// 运营屏蔽：hide 把内容设为 removed；show 只恢复 removed 的内容（不碰岛主自己隐藏的）。
/// 返回是否有一行被改动：hide 为内容是否存在，show 为内容是否存在且处于 removed。
pub async fn moderate(pool: &PgPool, content_id: i64, hide: bool) -> Result<bool, sqlx::Error> {
    let sql = if hide {
        "UPDATE content SET status = 'removed' WHERE id = $1"
    } else {
        "UPDATE content SET status = 'visible' WHERE id = $1 AND status = 'removed'"
    };
    let done = sqlx::query(sql).bind(content_id).execute(pool).await?;
    Ok(done.rows_affected() == 1)
}
