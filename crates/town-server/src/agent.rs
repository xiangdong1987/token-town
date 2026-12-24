//! AI 凭据与调用者鉴权。
//!
//! 浏览器只用会话 cookie；AI 只用 `Authorization: Bearer tt_…`。请求只要带了 Authorization 头，
//! 就只按 AI 凭据认证，绝不回落到 cookie。令牌只保存 SHA-256 摘要，明文只在创建时返回一次，不写日志。
//!
//! 处理函数用提取器声明自己接受谁：
//! - [`Session`]：只接受浏览器会话（默认选它；新接口没有特别理由都用它）。
//! - [`Reader`]：AI 可读接口，会话或 Bearer 都行。
//! - [`Proposer`]：只接受 propose 范围的 Bearer（提交提案）。
//! - [`NoAgent`]：无需登录但也不接受 Bearer（兑换邀请码、注销）。

use axum::Json;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

use crate::AppState;
use crate::auth::{self, Player};
use crate::error::{ApiError, ApiResult};

pub(crate) const TOKEN_PREFIX: &str = "tt_";
/// 令牌随机部分：32 字节的十六进制。
const TOKEN_HEX_LEN: usize = 64;
const DEFAULT_TTL_HOURS: i64 = 24;
const MAX_TTL_HOURS: i64 = 7 * 24;
pub(crate) const LABEL_MAX_CHARS: usize = 32;
const PAGE_GRANTS: i64 = 50;

/// 凭据范围：read 只能读；propose 还能提交提案（提案仍须本人确认）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Read,
    Propose,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Read => "read",
            Scope::Propose => "propose",
        }
    }

    fn parse(s: &str) -> Option<Scope> {
        match s {
            "read" => Some(Scope::Read),
            "propose" => Some(Scope::Propose),
            _ => None,
        }
    }
}

/// 发起请求的一方。
pub enum Caller {
    Browser(Player),
    Agent {
        player: Player,
        grant_id: i64,
        scope: Scope,
    },
}

impl Caller {
    pub fn player(&self) -> &Player {
        match self {
            Caller::Browser(p) | Caller::Agent { player: p, .. } => p,
        }
    }
}

fn not_allowed() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "AGENT_NOT_ALLOWED",
        "AI 凭据不能使用这个接口",
    )
}

pub fn token_invalid() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "AGENT_TOKEN_INVALID",
        "AI 凭据无效、已过期或已撤销",
    )
}

fn grant_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "GRANT_NOT_FOUND", "找不到这个凭据")
}

/// 从 `Bearer tt_<64 位十六进制>` 取出令牌；格式不对返回 None（不查库）。
fn parse_bearer(value: &HeaderValue) -> Option<&str> {
    let (scheme, token) = value.to_str().ok()?.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let hex = token.strip_prefix(TOKEN_PREFIX)?;
    (hex.len() == TOKEN_HEX_LEN && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(token)
}

/// 唯一的鉴权入口。带 Authorization 头时只按 AI 凭据认证：`allow_agent=false` → AGENT_NOT_ALLOWED，
/// 令牌无效 / 过期 / 撤销 → AGENT_TOKEN_INVALID。没有该头时按会话 cookie 认证。
pub async fn current_caller(
    state: &AppState,
    headers: &HeaderMap,
    jar: &CookieJar,
    allow_agent: bool,
) -> ApiResult<Caller> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let Some(value) = values.next() else {
        return Ok(Caller::Browser(auth::current(state, jar).await?));
    };
    if !allow_agent {
        return Err(not_allowed());
    }
    if values.next().is_some() {
        return Err(token_invalid());
    }
    let token = parse_bearer(value).ok_or_else(token_invalid)?;
    let row: Option<(i64, String, i64, String)> = sqlx::query_as(
        "UPDATE agent_grants g SET last_used_at = now()
         FROM players p
         WHERE g.token_hash = $1 AND g.world_id = $2 AND g.revoked_at IS NULL
           AND g.expires_at > now() AND p.id = g.player_id
         RETURNING g.id, g.scope, p.id, p.nickname",
    )
    .bind(auth::digest(token))
    .bind(state.world_id)
    .fetch_optional(&state.pool)
    .await?;
    let (grant_id, scope, id, nickname) = row.ok_or_else(token_invalid)?;
    let scope = Scope::parse(&scope).ok_or_else(token_invalid)?;
    Ok(Caller::Agent {
        player: Player { id, nickname },
        grant_id,
        scope,
    })
}

/// 只接受浏览器会话的已登录玩家。带 Authorization 头 → 401 AGENT_NOT_ALLOWED。
pub struct Session(pub Player);

impl FromRequestParts<AppState> for Session {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let jar = CookieJar::from_headers(&parts.headers);
        match current_caller(state, &parts.headers, &jar, false).await? {
            Caller::Browser(p) => Ok(Session(p)),
            Caller::Agent { .. } => Err(not_allowed()),
        }
    }
}

/// AI 可读接口的调用者：会话或 Bearer。只用于只读接口。
pub struct Reader(pub Caller);

impl FromRequestParts<AppState> for Reader {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let jar = CookieJar::from_headers(&parts.headers);
        Ok(Reader(
            current_caller(state, &parts.headers, &jar, true).await?,
        ))
    }
}

/// 公开只读接口的调用者：带 Authorization 头时按 AI 凭据认证（无效即报错）；
/// 否则按会话 cookie，没有或已失效的会话是游客（None），不报错。
pub struct Viewer(pub Option<Caller>);

impl Viewer {
    /// 调用者的玩家 id；游客为 None。
    pub fn player_id(&self) -> Option<i64> {
        self.0.as_ref().map(|c| c.player().id)
    }
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let jar = CookieJar::from_headers(&parts.headers);
        if parts.headers.contains_key(header::AUTHORIZATION) {
            return Ok(Viewer(Some(
                current_caller(state, &parts.headers, &jar, true).await?,
            )));
        }
        Ok(Viewer(
            auth::current_opt(state, &jar).await?.map(Caller::Browser),
        ))
    }
}

/// 提交提案的 AI：只接受 Bearer，且凭据范围须为 propose。
/// 没带 Authorization 头（浏览器会话或未登录）→ 401 AGENT_REQUIRED；read 范围 → 403 AGENT_SCOPE。
pub struct Proposer {
    pub player: Player,
    pub grant_id: i64,
}

impl FromRequestParts<AppState> for Proposer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        if !parts.headers.contains_key(header::AUTHORIZATION) {
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "AGENT_REQUIRED",
                "提案只能由 AI 凭据提交；网页请直接操作",
            ));
        }
        let jar = CookieJar::from_headers(&parts.headers);
        match current_caller(state, &parts.headers, &jar, true).await? {
            Caller::Agent {
                player,
                grant_id,
                scope: Scope::Propose,
            } => Ok(Proposer { player, grant_id }),
            Caller::Agent { .. } => Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "AGENT_SCOPE",
                "这个 AI 凭据只能读取，不能提交提案",
            )),
            // 有 Authorization 头时 current_caller 只会返回 Agent。
            Caller::Browser(_) => Err(token_invalid()),
        }
    }
}

/// 无需登录、但不接受 AI 凭据的接口。
pub struct NoAgent;

impl<S: Send + Sync> FromRequestParts<S> for NoAgent {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> ApiResult<Self> {
        if parts.headers.contains_key(header::AUTHORIZATION) {
            return Err(not_allowed());
        }
        Ok(NoAgent)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateBody {
    scope: String,
    label: String,
    ttl_hours: Option<i64>,
}

fn clean_label(raw: &str) -> ApiResult<String> {
    let l = raw.trim();
    if l.is_empty() || l.chars().count() > LABEL_MAX_CHARS || l.chars().any(char::is_control) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_TEXT",
            "名称需为 1–32 个字符",
        ));
    }
    Ok(l.to_owned())
}

/// 凭据列：编号、范围、名称、创建、过期、撤销、最后使用（UTC 文本）、类型、连接到期。不含摘要。
const GRANT_COLUMNS: &str = "id, scope, label,
    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
    to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
    to_char(revoked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
    to_char(last_used_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
    kind,
    to_char(connection_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

type GrantRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
);

fn grant_json(
    (id, scope, label, created, expires, revoked, used, kind, connection_expires): GrantRow,
) -> Value {
    json!({
        "id": id,
        "scope": scope,
        "label": label,
        "createdAt": created,
        "expiresAt": expires,
        "revokedAt": revoked,
        "lastUsedAt": used,
        "kind": kind,
        "connectionExpiresAt": connection_expires,
    })
}

/// 创建凭据：`{scope, label, ttlHours?}`，有效期默认 24 小时、最长 7 天。明文令牌只在此返回一次。
pub async fn create_grant(
    State(state): State<AppState>,
    Session(player): Session,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let body: CreateBody =
        serde_json::from_value(body).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let scope = Scope::parse(&body.scope)
        .ok_or_else(|| ApiError::bad_request("scope 只能是 read 或 propose"))?;
    let label = clean_label(&body.label)?;
    let ttl = body.ttl_hours.unwrap_or(DEFAULT_TTL_HOURS);
    if !(1..=MAX_TTL_HOURS).contains(&ttl) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_TTL",
            "有效期需为 1–168 小时",
        ));
    }
    let token = format!("{TOKEN_PREFIX}{}", auth::random_token());
    let row: GrantRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(hours => $6))
         RETURNING {GRANT_COLUMNS}"
    )))
    .bind(state.world_id)
    .bind(player.id)
    .bind(scope.as_str())
    .bind(&label)
    .bind(auth::digest(&token))
    .bind(i32::try_from(ttl).unwrap_or(1))
    .fetch_one(&state.pool)
    .await?;
    let mut out = grant_json(row);
    out["token"] = json!(token);
    Ok(Json(out))
}

/// 本人在本世界的凭据，最新的在前：全部有效的，加上最近的 50 个（含已撤销 / 已过期）。不含令牌。
/// 授权连接的访问令牌每天轮换，按连接到期算有效。
pub async fn list_grants(
    State(state): State<AppState>,
    Session(player): Session,
) -> ApiResult<Json<Value>> {
    let rows: Vec<GrantRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRANT_COLUMNS} FROM agent_grants
         WHERE world_id = $1 AND player_id = $2
           AND ((revoked_at IS NULL AND COALESCE(connection_expires_at, expires_at) > now())
                OR id IN (SELECT id FROM agent_grants WHERE world_id = $1 AND player_id = $2
                          ORDER BY id DESC LIMIT $3))
         ORDER BY id DESC"
    )))
    .bind(state.world_id)
    .bind(player.id)
    .bind(PAGE_GRANTS)
    .fetch_all(&state.pool)
    .await?;
    let items: Vec<Value> = rows.into_iter().map(grant_json).collect();
    Ok(Json(json!({ "items": items })))
}

/// 撤销整条凭据（连接），立即生效；同一事务内把它提交的待确认提案全部置为 revoked。
/// 返回被作废的提案编号，调用方提交事务后逐个 `proposals::notify`。重复撤销保留第一次的时间。
///
/// 锁顺序：凭据行 → 提案行（提案确认只读凭据、不锁它，所以不会与此成环）。
pub(crate) async fn revoke_connection(
    tx: &mut PgConnection,
    grant_id: i64,
) -> sqlx::Result<Vec<i64>> {
    sqlx::query("UPDATE agent_grants SET revoked_at = COALESCE(revoked_at, now()) WHERE id = $1")
        .bind(grant_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query_scalar(
        "UPDATE proposals SET status = 'revoked', decided_at = now(),
                payload = CASE WHEN kind IN ('artifact', 'wonder') THEN payload - 'content' ELSE payload END
         WHERE grant_id = $1 AND status = 'pending' RETURNING id",
    )
    .bind(grant_id)
    .fetch_all(&mut *tx)
    .await
}

/// 撤销本人的凭据（见 [`revoke_connection`]）。别人的凭据一律 404。
pub async fn revoke_grant(
    State(state): State<AppState>,
    Session(player): Session,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let mut tx = state.pool.begin().await?;
    let owned: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM agent_grants WHERE id = $1 AND world_id = $2 AND player_id = $3 FOR UPDATE",
    )
    .bind(id)
    .bind(state.world_id)
    .bind(player.id)
    .fetch_optional(&mut *tx)
    .await?;
    owned.ok_or_else(grant_not_found)?;
    let revoked = revoke_connection(&mut tx, id).await?;
    let row: GrantRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRANT_COLUMNS} FROM agent_grants WHERE id = $1"
    )))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    for proposal_id in revoked {
        crate::proposals::notify(&state, player.id, proposal_id, "revoked");
    }
    Ok(Json(grant_json(row)))
}
