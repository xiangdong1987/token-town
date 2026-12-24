//! 经济管理后台 /admin/v1：只给运营使用，和玩家接口完全隔离。
//!
//! - 身份只来自 `town_admin` Cookie（[`auth::Admin`] / [`auth::Operator`] 提取器），
//!   玩家会话和 AI 令牌（Authorization 头）一律不认；不签发任何 MCP 凭据。
//! - 查询只读；所有改动走 [`actions`]，写只追加的处置记录。

pub mod actions;
pub mod auth;
pub mod totp;
mod wonders;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use actions::{ACTION_COLUMNS, ActionRow, member_not_found, row_json};
use auth::{Admin, Operator};

pub use auth::{
    AccountError, Credentials, Role, create_admin, disable_admin, link_github, reset_admin,
    unlink_github,
};

const PAGE_MEMBERS: i64 = 50;
const PAGE_LEDGER: i64 = 100;
const PAGE_ACTIONS: i64 = 100;
const DEFAULT_DAYS: i64 = 14;
const MAX_DAYS: i64 = 90;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/v1/login", post(login))
        .route("/admin/v1/login/github", post(login_github))
        .route("/admin/v1/login/methods", get(login_methods))
        .route("/admin/v1/logout", post(logout))
        .route("/admin/v1/me", get(me))
        .route("/admin/v1/overview", get(overview))
        .route("/admin/v1/members", get(members))
        .route("/admin/v1/members/{id}", get(member))
        .route("/admin/v1/members/{id}/ledger", get(member_ledger))
        .route("/admin/v1/actions", get(list_actions).post(create_action))
        .route("/admin/v1/wonders", get(wonders::list))
        .route("/admin/v1/wonders/{id}/preview.png", get(wonders::preview))
        // /admin/v1 下其他路径一律 JSON 404，不落到前端页面。
        .route("/admin/v1", any(not_found))
        .route("/admin/v1/{*rest}", any(not_found))
}

async fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "NOT_FOUND", "没有这个后台接口")
}

#[derive(Deserialize)]
struct LoginBody {
    username: String,
    password: String,
    code: String,
}

async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<LoginBody>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let (admin, cookie) =
        auth::login(&state.pool, &body.username, &body.password, &body.code).await?;
    Ok((jar.add(cookie), Json(admin_json(&admin))))
}

#[derive(Deserialize)]
struct GithubLoginBody {
    code: String,
}

/// GitHub 回调之后的第二步：凭登录票 cookie 加验证码换后台会话，并删除登录票。
async fn login_github(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<GithubLoginBody>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let (admin, cookie) = auth::login_github(&state.pool, &jar, &body.code).await?;
    Ok((
        jar.add(auth::clear_ticket()).add(cookie),
        Json(admin_json(&admin)),
    ))
}

/// 登录页可用的方式：配置了 GitHub 时显示「用 GitHub 登录」。不需要登录。
async fn login_methods(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "github": state.github.is_some() }))
}

async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> ApiResult<(CookieJar, Json<Value>)> {
    Ok((
        auth::logout(&state.pool, jar).await?,
        Json(json!({ "ok": true })),
    ))
}

fn admin_json(admin: &Admin) -> Value {
    json!({ "id": admin.id, "username": admin.username, "role": admin.role.as_str() })
}

async fn me(admin: Admin) -> Json<Value> {
    Json(admin_json(&admin))
}

#[derive(Deserialize)]
struct OverviewQuery {
    days: Option<i64>,
}

/// 总览：世界总币量（= 所有成员余额）、账本合计（应与总币量相等）、按 UTC 自然日的发币与回收、成交。
/// 发币 = 当日除 sale 外的正向账本合计，回收 = 除 purchase 外的负向账本合计（玩家之间的转手不计）。
async fn overview(
    _: Admin,
    State(state): State<AppState>,
    Query(q): Query<OverviewQuery>,
) -> ApiResult<Json<Value>> {
    let days = q.days.unwrap_or(DEFAULT_DAYS).clamp(1, MAX_DAYS);
    let (members, total): (i64, i64) = sqlx::query_as(
        "SELECT count(*), COALESCE(sum(balance), 0)::BIGINT FROM memberships WHERE world_id = $1",
    )
    .bind(state.world_id)
    .fetch_one(&state.pool)
    .await?;
    let ledger_total: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(delta), 0)::BIGINT FROM ledger WHERE world_id = $1",
    )
    .bind(state.world_id)
    .fetch_one(&state.pool)
    .await?;
    let frozen: i64 =
        sqlx::query_scalar("SELECT count(*) FROM member_flags WHERE world_id = $1 AND frozen")
            .bind(state.world_id)
            .fetch_one(&state.pool)
            .await?;

    let since = "date_trunc('day', now() AT TIME ZONE 'UTC') - make_interval(days => $2::INT - 1)";
    let flows: Vec<(String, String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD'), reason, sum(delta)::BIGINT
         FROM ledger WHERE world_id = $1 AND created_at AT TIME ZONE 'UTC' >= {since}
         GROUP BY 1, 2 ORDER BY 1, 2"
    )))
    .bind(state.world_id)
    .bind(days as i32)
    .fetch_all(&state.pool)
    .await?;
    let sums: Vec<(String, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD'),
                COALESCE(sum(delta) FILTER (WHERE delta > 0 AND reason <> 'sale'), 0)::BIGINT,
                COALESCE(-sum(delta) FILTER (WHERE delta < 0 AND reason <> 'purchase'), 0)::BIGINT
         FROM ledger WHERE world_id = $1 AND created_at AT TIME ZONE 'UTC' >= {since}
         GROUP BY 1"
    )))
    .bind(state.world_id)
    .bind(days as i32)
    .fetch_all(&state.pool)
    .await?;
    let trades: Vec<(String, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD'), count(*), sum(unit_price)::BIGINT
         FROM purchases WHERE world_id = $1 AND created_at AT TIME ZONE 'UTC' >= {since}
         GROUP BY 1"
    )))
    .bind(state.world_id)
    .bind(days as i32)
    .fetch_all(&state.pool)
    .await?;
    let day_list: Vec<String> = sqlx::query_scalar(
        "SELECT to_char(d, 'YYYY-MM-DD') FROM generate_series(
             date_trunc('day', now() AT TIME ZONE 'UTC') - make_interval(days => $1::INT - 1),
             date_trunc('day', now() AT TIME ZONE 'UTC'), interval '1 day') AS d",
    )
    .bind(days as i32)
    .fetch_all(&state.pool)
    .await?;

    let daily: Vec<Value> = day_list
        .iter()
        .map(|day| {
            let by_reason: serde_json::Map<String, Value> = flows
                .iter()
                .filter(|(d, ..)| d == day)
                .map(|(_, reason, sum)| (reason.clone(), json!(sum)))
                .collect();
            let (issued, sunk) = sums
                .iter()
                .find(|(d, ..)| d == day)
                .map_or((0, 0), |(_, i, s)| (*i, *s));
            let (count, volume) = trades
                .iter()
                .find(|(d, ..)| d == day)
                .map_or((0, 0), |(_, c, v)| (*c, *v));
            json!({
                "day": day,
                "issued": issued,
                "sunk": sunk,
                "byReason": by_reason,
                "trades": count,
                "tradeVolume": volume,
            })
        })
        .collect();

    Ok(Json(json!({
        "members": members,
        "frozenMembers": frozen,
        "totalCoins": total,
        "ledgerTotal": ledger_total,
        "reconciled": total == ledger_total,
        "days": days,
        "daily": daily,
    })))
}

#[derive(Deserialize)]
struct MembersQuery {
    q: Option<String>,
}

type MemberRow = (i64, String, i32, bool, String);

const MEMBER_COLUMNS: &str = "p.id, p.nickname, m.balance, COALESCE(f.frozen, false),
    to_char(m.joined_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";
const MEMBER_FROM: &str = "FROM memberships m JOIN players p ON p.id = m.player_id
    LEFT JOIN member_flags f ON f.world_id = m.world_id AND f.player_id = m.player_id";

fn member_json(r: &MemberRow) -> Value {
    json!({ "id": r.0, "nickname": r.1, "balance": r.2, "frozen": r.3, "joinedAt": r.4 })
}

/// 按昵称（包含）或玩家编号搜索成员，最新入驻在前。
async fn members(
    _: Admin,
    State(state): State<AppState>,
    Query(q): Query<MembersQuery>,
) -> ApiResult<Json<Value>> {
    let q = q.q.unwrap_or_default();
    let q = q.trim();
    let id: Option<i64> = q.parse().ok();
    let pattern = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let rows: Vec<MemberRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {MEMBER_COLUMNS} {MEMBER_FROM}
         WHERE m.world_id = $1 AND ($2 = '' OR p.nickname ILIKE $3 OR p.id = $4)
         ORDER BY m.joined_at DESC, p.id DESC LIMIT $5"
    )))
    .bind(state.world_id)
    .bind(q)
    .bind(&pattern)
    .bind(id)
    .bind(PAGE_MEMBERS)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        json!({ "members": rows.iter().map(member_json).collect::<Vec<_>>() }),
    ))
}

async fn member(
    _: Admin,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let row: Option<(i64, String, i32, bool, String, Option<String>)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {MEMBER_COLUMNS}, f.reason {MEMBER_FROM}
             WHERE m.world_id = $1 AND m.player_id = $2"
        )))
        .bind(state.world_id)
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    let (pid, nickname, balance, frozen, joined, flag_reason) = row.ok_or_else(member_not_found)?;
    let mut out = member_json(&(pid, nickname, balance, frozen, joined));
    out["frozenReason"] = json!(if frozen { flag_reason } else { None });
    let (bought, sold): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE buyer_id = $2), count(*) FILTER (WHERE seller_id = $2)
         FROM purchases WHERE world_id = $1",
    )
    .bind(state.world_id)
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    out["purchases"] = json!(bought);
    out["sales"] = json!(sold);
    Ok(Json(out))
}

#[derive(Deserialize)]
struct PageQuery {
    /// 只取编号小于它的记录（翻页）。
    before: Option<i64>,
    #[serde(rename = "playerId")]
    player_id: Option<i64>,
}

/// 玩家账本流水，新的在前。只读。
async fn member_ledger(
    _: Admin,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<PageQuery>,
) -> ApiResult<Json<Value>> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memberships WHERE world_id = $1 AND player_id = $2)",
    )
    .bind(state.world_id)
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    if !exists {
        return Err(member_not_found());
    }
    type Row = (i64, i32, String, i32, Option<i64>, Option<i64>, String);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, delta, reason, balance_after, command_id, admin_action_id,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM ledger WHERE world_id = $1 AND player_id = $2 AND ($3::BIGINT IS NULL OR id < $3)
         ORDER BY id DESC LIMIT $4",
    )
    .bind(state.world_id)
    .bind(id)
    .bind(q.before)
    .bind(PAGE_LEDGER)
    .fetch_all(&state.pool)
    .await?;
    let entries: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.0, "delta": r.1, "reason": r.2, "balanceAfter": r.3,
                "commandId": r.4, "adminActionId": r.5, "createdAt": r.6,
            })
        })
        .collect();
    let next = (entries.len() as i64 == PAGE_LEDGER)
        .then(|| entries.last().map(|e| e["id"].clone()))
        .flatten();
    Ok(Json(json!({ "entries": entries, "nextBefore": next })))
}

/// 处置记录，新的在前；可按玩家过滤。
async fn list_actions(
    _: Admin,
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
) -> ApiResult<Json<Value>> {
    let rows: Vec<ActionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACTION_COLUMNS} FROM admin_actions a
         JOIN admin_users u ON u.id = a.admin_id
         LEFT JOIN players p ON p.id = a.target_player_id
         WHERE a.world_id = $1 AND ($2::BIGINT IS NULL OR a.target_player_id = $2)
           AND ($3::BIGINT IS NULL OR a.id < $3)
         ORDER BY a.id DESC LIMIT $4"
    )))
    .bind(state.world_id)
    .bind(q.player_id)
    .bind(q.before)
    .bind(PAGE_ACTIONS)
    .fetch_all(&state.pool)
    .await?;
    let actions: Vec<Value> = rows.into_iter().map(row_json).collect();
    let next = (actions.len() as i64 == PAGE_ACTIONS)
        .then(|| actions.last().map(|a| a["id"].clone()))
        .flatten();
    Ok(Json(json!({ "actions": actions, "nextBefore": next })))
}

async fn create_action(
    Operator(admin): Operator,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let key = headers.get("Idempotency-Key").and_then(|v| v.to_str().ok());
    Ok(Json(actions::execute(&state, &admin, key, body).await?))
}
