//! 人工处置：冻结、解冻、调整单，奇观的下架与恢复。每次处置在一个事务里写一条只追加的
//! admin_actions 记录；调整单另写一行 admin_adjust 账本（新行，不改旧行），调整后余额不得为负。

use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

use super::auth::Admin;
use crate::AppState;
use crate::auth::digest;
use crate::commands::notify_islands;
use crate::error::{ApiError, ApiResult};
use crate::wonders;

const MAX_KEY_LEN: usize = 128;
const MAX_REASON_CHARS: usize = 500;
/// 单笔调整的金额上限（绝对值）。
pub const MAX_ADJUST: i64 = 100_000;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum ActionBody {
    Freeze {
        #[serde(rename = "playerId")]
        player_id: i64,
        reason: String,
    },
    Unfreeze {
        #[serde(rename = "playerId")]
        player_id: i64,
        reason: String,
    },
    Adjust {
        #[serde(rename = "playerId")]
        player_id: i64,
        amount: i64,
        reason: String,
    },
    Takedown {
        #[serde(rename = "wonderId")]
        wonder_id: i64,
        reason: String,
    },
    Restore {
        #[serde(rename = "wonderId")]
        wonder_id: i64,
        reason: String,
    },
}

/// 处置请求指向谁。
enum Target {
    Player(i64),
    Wonder(i64),
}

/// 被处置的奇观。这几项建成后不会变。
struct TargetWonder {
    id: i64,
    island_id: i64,
    author_id: i64,
    title: String,
    /// 所在岛的版本号（已锁住这座岛；处置不改它，只用来通知打开着的页面）。
    version: i64,
}

/// 执行一次处置。同一运营、同一键、同一内容返回原结果；换内容返回 IDEMPOTENCY_CONFLICT。
/// 失败时整个事务回滚，不留处置记录。
pub async fn execute(
    state: &AppState,
    admin: &Admin,
    key: Option<&str>,
    body: Value,
) -> ApiResult<Value> {
    let key = key
        .filter(|k| !k.is_empty() && k.len() <= MAX_KEY_LEN)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "IDEMPOTENCY_KEY_REQUIRED",
                "处置需要 1–128 字符的 Idempotency-Key",
            )
        })?;
    let hash = digest(&body.to_string());
    let mut tx = state.pool.begin().await?;
    if let Some(result) = replay(&mut tx, admin.id, key, &hash).await? {
        return Ok(result);
    }
    let action: ActionBody = serde_json::from_value(body.clone())
        .map_err(|e| ApiError::bad_request(format!("处置格式错误：{e}")))?;
    use Target::{Player, Wonder};
    let (kind, target, reason, amount) = match action {
        ActionBody::Freeze { player_id, reason } => ("freeze", Player(player_id), reason, None),
        ActionBody::Unfreeze { player_id, reason } => ("unfreeze", Player(player_id), reason, None),
        ActionBody::Adjust {
            player_id,
            amount,
            reason,
        } => ("adjust", Player(player_id), reason, Some(amount)),
        ActionBody::Takedown { wonder_id, reason } => ("takedown", Wonder(wonder_id), reason, None),
        ActionBody::Restore { wonder_id, reason } => ("restore", Wonder(wonder_id), reason, None),
    };
    let reason = clean_reason(&reason)?;

    // 奇观的处置以作者为对象。锁顺序与建成、拆除一致：岛 → 成员 → 奇观（举报是岛 → 奇观）。
    let (player_id, wonder) = match target {
        Player(id) => (id, None),
        Wonder(id) => {
            let wonder = lock_wonder_island(&mut tx, state.world_id, id).await?;
            (wonder.author_id, Some(wonder))
        }
    };
    // 锁成员行：与玩家的经济写入（同样先锁成员行再查冻结）串行。
    let balance: Option<i32> = sqlx::query_scalar(
        "SELECT balance FROM memberships WHERE world_id = $1 AND player_id = $2 FOR UPDATE",
    )
    .bind(state.world_id)
    .bind(player_id)
    .fetch_optional(&mut *tx)
    .await?;
    let balance = i64::from(balance.ok_or_else(member_not_found)?);
    // 等锁期间同键的另一个请求可能已提交：按它的结果回答，不重复处置。
    if let Some(result) = replay(&mut tx, admin.id, key, &hash).await? {
        return Ok(result);
    }
    let frozen: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT frozen FROM member_flags WHERE world_id = $1 AND player_id = $2), false)",
    )
    .bind(state.world_id)
    .bind(player_id)
    .fetch_one(&mut *tx)
    .await?;

    // 锁住奇观行并读它现在的状态：(是否已下架, 是否复核过)。
    let flags = match &wonder {
        Some(w) => Some(lock_wonder(&mut tx, w.id).await?),
        None => None,
    };

    let payload = match (kind, amount) {
        ("freeze", _) if frozen => return Err(conflict("ALREADY_FROZEN", "该玩家已经被冻结")),
        ("unfreeze", _) if !frozen => return Err(conflict("NOT_FROZEN", "该玩家没有被冻结")),
        ("adjust", Some(amount)) => {
            if amount == 0 || amount.abs() > MAX_ADJUST {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "INVALID_AMOUNT",
                    format!("调整金额须为非零整数，绝对值不超过 {MAX_ADJUST}"),
                ));
            }
            let after = balance + amount;
            if after < 0 || after > i64::from(i32::MAX) {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "BALANCE_NEGATIVE",
                    format!("当前余额 {balance}，扣回 {} 后会变成负数", -amount),
                ));
            }
            json!({ "amount": amount, "balanceBefore": balance, "balanceAfter": after })
        }
        // 多人举报自动隐藏、还没复核的可以下架，即确认。
        ("takedown", _) if flags == Some((true, true)) => {
            return Err(conflict("ALREADY_HIDDEN", "这件奇观已经下架了"));
        }
        ("restore", _) if flags.is_some_and(|(hidden, _)| !hidden) => {
            return Err(conflict("NOT_HIDDEN", "这件奇观没有被下架"));
        }
        _ => match &wonder {
            Some(w) => json!({ "wonderId": w.id, "islandId": w.island_id, "title": w.title }),
            None => json!({}),
        },
    };

    let inserted: Option<i64> = sqlx::query_scalar(
        "INSERT INTO admin_actions (admin_id, world_id, action, target_player_id, reason, payload, idempotency_key, payload_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (admin_id, idempotency_key) DO NOTHING RETURNING id",
    )
    .bind(admin.id)
    .bind(state.world_id)
    .bind(kind)
    .bind(player_id)
    .bind(&reason)
    .bind(&payload)
    .bind(key)
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(action_id) = inserted else {
        // 同键的另一个请求刚提交：放弃本次改动，按那一次的结果回答。
        tx.rollback().await?;
        let mut tx = state.pool.begin().await?;
        return replay(&mut tx, admin.id, key, &hash)
            .await?
            .ok_or_else(|| conflict("IDEMPOTENCY_CONFLICT", "请重试"));
    };

    match kind {
        "freeze" | "unfreeze" => {
            sqlx::query(
                "INSERT INTO member_flags (world_id, player_id, frozen, reason, admin_action_id)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (world_id, player_id) DO UPDATE
                 SET frozen = EXCLUDED.frozen, reason = EXCLUDED.reason,
                     admin_action_id = EXCLUDED.admin_action_id, updated_at = now()",
            )
            .bind(state.world_id)
            .bind(player_id)
            .bind(kind == "freeze")
            .bind(&reason)
            .bind(action_id)
            .execute(&mut *tx)
            .await?;
        }
        "takedown" => {
            sqlx::query(
                "UPDATE wonders SET hidden_at = COALESCE(hidden_at, now()), hidden_reason = $2,
                        reviewed_at = now()
                 WHERE id = $1",
            )
            .bind(wonder.as_ref().map(|w| w.id))
            .bind(&reason)
            .execute(&mut *tx)
            .await?;
        }
        "restore" => {
            // reviewed_at：复核过的不再自动下架，拆除后图集也要保留。
            sqlx::query(
                "UPDATE wonders SET hidden_at = NULL, hidden_reason = NULL, reviewed_at = now()
                 WHERE id = $1",
            )
            .bind(wonder.as_ref().map(|w| w.id))
            .execute(&mut *tx)
            .await?;
        }
        _ => {
            let amount = payload["amount"].as_i64().unwrap_or_default();
            let after = payload["balanceAfter"].as_i64().unwrap_or_default();
            sqlx::query(
                "INSERT INTO ledger (command_id, admin_action_id, world_id, player_id, delta, reason, balance_after)
                 VALUES (NULL, $1, $2, $3, $4, 'admin_adjust', $5)",
            )
            .bind(action_id)
            .bind(state.world_id)
            .bind(player_id)
            .bind(amount as i32)
            .bind(after as i32)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE memberships SET balance = $1 WHERE world_id = $2 AND player_id = $3",
            )
            .bind(after as i32)
            .bind(state.world_id)
            .bind(player_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    let result = action_json(&mut tx, action_id).await?;
    tx.commit().await?;
    if let Some(w) = wonder {
        notify_islands(state, &vec![(w.island_id, w.version)]);
    }
    Ok(result)
}

/// 查到奇观并锁住它所在的岛。
async fn lock_wonder_island(
    tx: &mut PgConnection,
    world_id: i64,
    wonder_id: i64,
) -> ApiResult<TargetWonder> {
    let (island_id, author_id, title): (i64, i64, String) = sqlx::query_as(
        "SELECT island_id, author_id, title FROM wonders WHERE id = $1 AND world_id = $2",
    )
    .bind(wonder_id)
    .bind(world_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(wonders::not_found)?;
    let version = sqlx::query_scalar("SELECT version FROM islands WHERE id = $1 FOR UPDATE")
        .bind(island_id)
        .fetch_one(&mut *tx)
        .await?;
    Ok(TargetWonder {
        id: wonder_id,
        island_id,
        author_id,
        title,
        version,
    })
}

/// 锁住还在岛上的奇观行，返回（是否已下架, 是否复核过）。
async fn lock_wonder(tx: &mut PgConnection, wonder_id: i64) -> ApiResult<(bool, bool)> {
    sqlx::query_as(
        "SELECT hidden_at IS NOT NULL, reviewed_at IS NOT NULL
         FROM wonders WHERE id = $1 AND removed_at IS NULL FOR UPDATE",
    )
    .bind(wonder_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(wonders::not_found)
}

/// 同键已有记录：内容相同返回原结果，不同返回 409。
async fn replay(
    tx: &mut PgConnection,
    admin_id: i64,
    key: &str,
    hash: &[u8],
) -> ApiResult<Option<Value>> {
    let row: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT id, payload_hash FROM admin_actions WHERE admin_id = $1 AND idempotency_key = $2",
    )
    .bind(admin_id)
    .bind(key)
    .fetch_optional(&mut *tx)
    .await?;
    match row {
        None => Ok(None),
        Some((_, old)) if old != hash => Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "同一个 Idempotency-Key 不能用于不同内容",
        )),
        Some((id, _)) => Ok(Some(action_json(tx, id).await?)),
    }
}

pub(super) const ACTION_COLUMNS: &str =
    "a.id, u.username, a.action, a.target_player_id, p.nickname, a.reason, a.payload,
    to_char(a.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

pub(super) type ActionRow = (
    i64,
    String,
    String,
    Option<i64>,
    Option<String>,
    String,
    Value,
    String,
);

pub(super) fn row_json(r: ActionRow) -> Value {
    json!({
        "id": r.0,
        "admin": r.1,
        "action": r.2,
        "playerId": r.3,
        "nickname": r.4,
        "reason": r.5,
        "payload": r.6,
        "createdAt": r.7,
    })
}

async fn action_json(tx: &mut PgConnection, id: i64) -> ApiResult<Value> {
    let row: ActionRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACTION_COLUMNS} FROM admin_actions a
         JOIN admin_users u ON u.id = a.admin_id
         LEFT JOIN players p ON p.id = a.target_player_id
         WHERE a.id = $1"
    )))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    Ok(row_json(row))
}

fn clean_reason(raw: &str) -> ApiResult<String> {
    let r = raw.trim();
    let n = r.chars().count();
    if n == 0 || n > MAX_REASON_CHARS {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "REASON_REQUIRED",
            format!("处置原因必填，最多 {MAX_REASON_CHARS} 字"),
        ));
    }
    Ok(r.to_owned())
}

fn conflict(code: &'static str, message: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message)
}

pub(super) fn member_not_found() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "MEMBER_NOT_FOUND",
        "找不到这位玩家（或尚未入驻）",
    )
}
