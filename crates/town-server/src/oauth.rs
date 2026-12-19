//! 远程 MCP 的 OAuth：授权服务器元数据（RFC 8414 / RFC 9728）、动态客户端注册（RFC 7591）、
//! 授权确认、令牌端点（授权码换令牌、刷新轮换）与撤销（RFC 7009）。
//!
//! 这里的错误按 RFC 6749/7591 返回 `{error, error_description}`，不用游戏的 `{code, message}`。

use axum::Form;
use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::agent::{Caller, LABEL_MAX_CHARS, TOKEN_PREFIX, current_caller, revoke_connection};
use crate::auth::{Player, digest, random_token};
use crate::error::{ApiError, ApiResult};

const MAX_REDIRECT_URIS: usize = 5;
const CLIENT_NAME_MAX_CHARS: usize = 64;
const DEFAULT_CLIENT_NAME: &str = "未命名的 AI 客户端";
/// 从未授权的客户端注册超过这么久后，在下一次注册时清理。
const STALE_CLIENT_HOURS: i32 = 24;
/// 单个回调地址的最大长度（字符数）。
const REDIRECT_URI_MAX_CHARS: usize = 2048;
/// 授权码有效期。
const CODE_TTL_MINUTES: i32 = 10;
/// 每位玩家同时有效的 oauth 连接上限。
const MAX_OAUTH_CONNECTIONS: i64 = 10;
/// 访问令牌有效期（且不晚于连接到期）。
const ACCESS_TTL_HOURS: i32 = 24;
/// 连接有效期：从授权码换令牌时算起，不滑动。
const CONNECTION_DAYS: i32 = 30;
/// 刷新宽限：上一个刷新令牌在轮换后这么多秒内仍可再用一次（客户端没收到响应时重试）。
const REFRESH_GRACE_SECS: f64 = 60.0;
const REFRESH_PREFIX: &str = "ttr_";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/oauth/authorize",
            get(authorize_get).post(authorize_post),
        )
        .route("/oauth/token", post(token))
        .route("/oauth/revoke", post(revoke))
        // 以上响应都含授权码、令牌或玩家信息：一律不缓存（只作用于上面这些路由）。
        .route_layer(axum::middleware::map_response(no_store))
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server),
        )
        // 其余 /.well-known/ 路径一律 404，不落到网页的 index.html（客户端探测元数据时要看到 404）。
        .route("/.well-known/", any(well_known_not_found))
        .route("/.well-known/{*rest}", any(well_known_not_found))
        .route("/oauth/register", post(register))
}

async fn well_known_not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

async fn no_store(mut res: Response) -> Response {
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// OAuth 端点的错误响应：`{error, error_description}`，不缓存。
fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    let mut res = (
        status,
        Json(json!({"error": error, "error_description": description})),
    )
        .into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn bad_request(error: &str, description: &str) -> Response {
    oauth_error(StatusCode::BAD_REQUEST, error, description)
}

async fn protected_resource(State(s): State<AppState>) -> Json<Value> {
    let p = s.public_url.trim_end_matches('/');
    Json(json!({
        "resource": format!("{p}/mcp"),
        "authorization_servers": [p],
        "scopes_supported": ["read", "propose"],
        "bearer_methods_supported": ["header"],
    }))
}

async fn authorization_server(State(s): State<AppState>) -> Json<Value> {
    let p = s.public_url.trim_end_matches('/');
    Json(json!({
        "issuer": p,
        "authorization_endpoint": format!("{p}/oauth/authorize"),
        "token_endpoint": format!("{p}/oauth/token"),
        "registration_endpoint": format!("{p}/oauth/register"),
        "revocation_endpoint": format!("{p}/oauth/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": ["read", "propose", "offline_access"],
        "authorization_response_iss_parameter_supported": true,
    }))
}

/// 拆开回调地址：返回（协议, 主机, 路径加查询）。不接受带 fragment、带用户信息或没有路径的回环地址。
/// 主机保持原样（IPv6 带方括号），端口单独去掉。
fn split_uri(uri: &str) -> Option<(&str, &str, &str)> {
    if uri.contains('#') || uri.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (scheme, rest) = uri.split_once("://")?;
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        let end = authority.find(']')?;
        let (host, tail) = authority.split_at(end + 1);
        if !(tail.is_empty() || tail.strip_prefix(':').is_some_and(valid_port)) {
            return None;
        }
        host
    } else {
        match authority.split_once(':') {
            Some((h, port)) if valid_port(port) => h,
            Some(_) => return None,
            None => authority,
        }
    };
    if host.is_empty() {
        return None;
    }
    Some((scheme, host, path))
}

fn valid_port(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 5
        && p.bytes().all(|b| b.is_ascii_digit())
        && p.parse::<u32>().is_ok_and(|n| n <= 65535)
}

/// `http://localhost|127.0.0.1|[::1][:端口]/路径`（RFC 8252 §7.3 的回环回调）。
pub(crate) fn is_loopback_redirect(uri: &str) -> bool {
    matches!(
        split_uri(uri),
        Some(("http", "localhost" | "127.0.0.1" | "[::1]", path)) if path.starts_with('/')
    )
}

/// 注册时的回调地址是否合法：回环地址（任意端口）或 https，不得带 fragment。
fn is_acceptable_redirect(uri: &str) -> bool {
    is_loopback_redirect(uri) || matches!(split_uri(uri), Some(("https", _, _)))
}

/// 授权请求里的回调地址是否匹配注册的那个：回环地址忽略端口，协议、主机、路径必须一致；其余必须完全相同。
pub(crate) fn redirect_matches(registered: &str, requested: &str) -> bool {
    if registered == requested {
        return true;
    }
    if !is_loopback_redirect(registered) || !is_loopback_redirect(requested) {
        return false;
    }
    split_uri(registered) == split_uri(requested)
}

async fn register(State(s): State<AppState>, body: Bytes) -> Response {
    let Ok(Value::Object(meta)) = serde_json::from_slice::<Value>(&body) else {
        return bad_request("invalid_client_metadata", "请求体必须是 JSON 对象");
    };
    match meta.get("token_endpoint_auth_method") {
        None | Some(Value::Null) => {}
        Some(Value::String(m)) if m == "none" => {}
        Some(_) => {
            return bad_request(
                "invalid_client_metadata",
                "只支持公共客户端：token_endpoint_auth_method 必须是 none",
            );
        }
    }
    let uris: Vec<&str> = match meta.get("redirect_uris") {
        Some(Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for v in a {
                match v.as_str() {
                    Some(u) => out.push(u),
                    None => {
                        return bad_request("invalid_redirect_uri", "redirect_uris 必须是字符串");
                    }
                }
            }
            out
        }
        _ => return bad_request("invalid_redirect_uri", "缺少 redirect_uris"),
    };
    if uris.is_empty() || uris.len() > MAX_REDIRECT_URIS {
        return bad_request("invalid_redirect_uri", "redirect_uris 需要 1 至 5 个地址");
    }
    if uris
        .iter()
        .any(|u| u.chars().count() > REDIRECT_URI_MAX_CHARS)
    {
        return bad_request("invalid_redirect_uri", "回调地址过长（最多 2048 个字符）");
    }
    if !uris.iter().all(|u| is_acceptable_redirect(u)) {
        return bad_request(
            "invalid_redirect_uri",
            "回调地址必须是 https，或本机回环地址（http://localhost、127.0.0.1、[::1]），且不能带 #",
        );
    }
    let name: String = match meta.get("client_name").and_then(Value::as_str) {
        Some(n) => n
            .chars()
            .filter(|c| !c.is_control())
            .take(CLIENT_NAME_MAX_CHARS)
            .collect::<String>()
            .trim()
            .to_owned(),
        None => String::new(),
    };
    let name = if name.is_empty() {
        DEFAULT_CLIENT_NAME.to_owned()
    } else {
        name
    };

    let client_id = random_token();
    let uri_strings: Vec<String> = uris.iter().map(|u| (*u).to_owned()).collect();
    let result: Result<(), sqlx::Error> = async {
        let mut tx = s.pool.begin().await?;
        sqlx::query(
            "DELETE FROM oauth_clients
             WHERE last_authorized_at IS NULL AND created_at < now() - make_interval(hours => $1)",
        )
        .bind(STALE_CLIENT_HOURS)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO oauth_clients (client_id, client_name, redirect_uris) VALUES ($1, $2, $3)",
        )
        .bind(&client_id)
        .bind(&name)
        .bind(&uri_strings)
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(e) = result {
        return server_error(&e);
    }
    let issued_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut res = (
        StatusCode::CREATED,
        Json(json!({
            "client_id": client_id,
            "client_id_issued_at": issued_at,
            "client_name": name,
            "redirect_uris": uri_strings,
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
        })),
    )
        .into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

// ---------- 授权确认（浏览器里的同意页） ----------

/// 授权请求参数。GET 的查询串与 POST 的 `params` 共用；多余参数忽略。
#[derive(Deserialize, Default)]
pub(crate) struct AuthorizeParams {
    response_type: Option<String>,
    client_id: Option<String>,
    redirect_uri: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    scope: Option<String>,
    state: Option<String>,
    resource: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsentBody {
    params: AuthorizeParams,
    scope: String,
    decision: String,
}

/// 校验通过的授权请求。
struct Checked {
    client_pk: i64,
    client_name: String,
    redirect: reqwest::Url,
    /// 请求里的回调地址原文（换令牌时要与它逐字比较）。
    redirect_raw: String,
    player: Player,
    default_scope: &'static str,
}

fn client_invalid() -> ApiError {
    // 不含任何跳转地址：client 或回调地址不可信时不能把玩家送过去。
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "OAUTH_CLIENT_INVALID",
        "这个授权请求无效，请回到 AI 应用重新发起连接",
    )
}

fn issuer(s: &AppState) -> &str {
    s.public_url.trim_end_matches('/')
}

/// 回调地址加上查询参数。请求里带了 `state`（哪怕是空串）就原样带回。
fn redirect_with(
    base: &reqwest::Url,
    pairs: &[(&str, &str)],
    state: Option<&str>,
    iss: &str,
) -> String {
    let mut url = base.clone();
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in pairs {
            q.append_pair(k, v);
        }
        if let Some(st) = state {
            q.append_pair("state", st);
        }
        q.append_pair("iss", iss);
    }
    url.into()
}

fn valid_challenge(c: &str) -> bool {
    (43..=128).contains(&c.len())
        && c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

/// 默认范围：只请求了 read 才是「只读」，其余（含 propose 或没写）都是「读取 + 提案」。
fn default_scope(requested: Option<&str>) -> &'static str {
    let has = |w: &str| requested.is_some_and(|s| s.split_whitespace().any(|x| x == w));
    if has("read") && !has("propose") {
        "read"
    } else {
        "propose"
    }
}

/// GET 与 POST 共用的完整校验。顺序：client 与回调地址 → 调用者（只收浏览器会话）→ 其余参数。
/// 外层 `Err` 是直接返回的接口错误；内层 `Err` 是要带回客户端的 `invalid_request` 跳转地址。
async fn check(
    s: &AppState,
    headers: &HeaderMap,
    jar: &CookieJar,
    p: &AuthorizeParams,
) -> ApiResult<Result<Checked, String>> {
    let (Some(client_id), Some(requested)) = (p.client_id.as_deref(), p.redirect_uri.as_deref())
    else {
        return Err(client_invalid());
    };
    let row: Option<(i64, String, Vec<String>)> = sqlx::query_as(
        "SELECT id, client_name, redirect_uris FROM oauth_clients WHERE client_id = $1",
    )
    .bind(client_id)
    .fetch_optional(&s.pool)
    .await?;
    let (client_pk, client_name, registered) = row.ok_or_else(client_invalid)?;
    if !registered.iter().any(|r| redirect_matches(r, requested)) {
        return Err(client_invalid());
    }
    let redirect = reqwest::Url::parse(requested).map_err(|_| client_invalid())?;

    let player = match current_caller(s, headers, jar, false).await? {
        Caller::Browser(player) => player,
        Caller::Agent { .. } => return Err(crate::agent::token_invalid()),
    };

    let iss = issuer(s);
    let state = p.state.as_deref();
    let bad = |why: &str| {
        Ok(Err(redirect_with(
            &redirect,
            &[("error", "invalid_request"), ("error_description", why)],
            state,
            iss,
        )))
    };
    if p.response_type.as_deref() != Some("code") {
        return bad("response_type 必须是 code");
    }
    match p.code_challenge.as_deref() {
        Some(c) if valid_challenge(c) => {}
        _ => return bad("缺少有效的 code_challenge"),
    }
    if p.code_challenge_method.as_deref() != Some("S256") {
        return bad("code_challenge_method 必须是 S256");
    }
    if let Some(r) = p.resource.as_deref() {
        let resource = format!("{iss}/mcp");
        if r != resource && r != iss {
            return bad("resource 不是本服务");
        }
    }
    Ok(Ok(Checked {
        client_pk,
        client_name,
        redirect,
        redirect_raw: requested.to_owned(),
        player,
        default_scope: default_scope(p.scope.as_deref()),
    }))
}

/// `GET /api/v1/oauth/authorize?<OAuth 参数>`：返回同意页要显示的信息，或要带回客户端的错误跳转。
async fn authorize_get(
    State(s): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    q: Result<Query<AuthorizeParams>, QueryRejection>,
) -> ApiResult<Json<Value>> {
    let Query(p) = q.map_err(|e| ApiError::bad_request(e.body_text()))?;
    match check(&s, &headers, &jar, &p).await? {
        Err(redirect) => Ok(Json(json!({ "redirect": redirect }))),
        Ok(c) => Ok(Json(json!({
            "clientName": c.client_name,
            "redirectHost": c.redirect.host_str().unwrap_or_default(),
            "defaultScope": c.default_scope,
            "nickname": c.player.nickname,
        }))),
    }
}

/// `POST /api/v1/oauth/authorize`：`{params, scope, decision}`，只收 JSON。同意则发授权码。
async fn authorize_post(
    State(s): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let body: ConsentBody =
        serde_json::from_value(body).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let c = match check(&s, &headers, &jar, &body.params).await? {
        Err(redirect) => return Ok(Json(json!({ "redirect": redirect }))),
        Ok(c) => c,
    };
    let iss = issuer(&s);
    let state = body.params.state.as_deref();
    let scope = match body.scope.as_str() {
        sc @ ("read" | "propose") => sc,
        _ => return Err(ApiError::bad_request("scope 只能是 read 或 propose")),
    };
    match body.decision.as_str() {
        "deny" => {
            let redirect = redirect_with(&c.redirect, &[("error", "access_denied")], state, iss);
            return Ok(Json(json!({ "redirect": redirect })));
        }
        "allow" => {}
        _ => return Err(ApiError::bad_request("decision 只能是 allow 或 deny")),
    }

    let code = format!("ttc_{}", random_token());
    let mut tx = s.pool.begin().await?;
    // 先锁住并标记客户端：它在这个事务里不会被「从未授权」的清理删掉。
    let marked: Option<i64> = sqlx::query_scalar(
        "UPDATE oauth_clients SET last_authorized_at = now() WHERE id = $1 RETURNING id",
    )
    .bind(c.client_pk)
    .fetch_optional(&mut *tx)
    .await?;
    if marked.is_none() {
        return Err(client_invalid());
    }
    // 同一客户端的旧连接会在换令牌时被替换，所以不计入上限。
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM agent_grants
         WHERE world_id = $1 AND player_id = $2 AND kind = 'oauth'
           AND revoked_at IS NULL AND connection_expires_at > now()
           AND oauth_client_id <> $3",
    )
    .bind(s.world_id)
    .bind(c.player.id)
    .bind(c.client_pk)
    .fetch_one(&mut *tx)
    .await?;
    if active >= MAX_OAUTH_CONNECTIONS {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "OAUTH_TOO_MANY",
            "已经连接了 10 个 AI 应用，请先到设置里断开一个",
        ));
    }
    sqlx::query(
        "INSERT INTO oauth_codes (code_hash, client_id, player_id, world_id, scope, redirect_uri,
                                  code_challenge, resource, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() + make_interval(mins => $9))",
    )
    .bind(digest(&code))
    .bind(c.client_pk)
    .bind(c.player.id)
    .bind(s.world_id)
    .bind(scope)
    .bind(&c.redirect_raw)
    .bind(body.params.code_challenge.as_deref().unwrap_or_default())
    .bind(body.params.resource.as_deref())
    .bind(CODE_TTL_MINUTES)
    .execute(&mut *tx)
    .await?;
    // 顺手清掉过期超过一天的授权码（留一天，让过期后再出示的码仍能被认出来）。
    // oauth_retired_refresh 不在这里清：它随连接最多存在 30 天。
    sqlx::query("DELETE FROM oauth_codes WHERE expires_at < now() - interval '1 day'")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let redirect = redirect_with(&c.redirect, &[("code", &code)], state, iss);
    Ok(Json(json!({ "redirect": redirect })))
}

// ---------- 令牌端点与撤销 ----------

/// `POST /oauth/token` 的表单参数；多余参数忽略。
#[derive(Deserialize)]
struct TokenParams {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    client_id: Option<String>,
    code_verifier: Option<String>,
    resource: Option<String>,
    refresh_token: Option<String>,
}

/// `POST /oauth/revoke` 的表单参数。`token_type_hint` 只是提示，两类令牌都会去找。
#[derive(Deserialize)]
struct RevokeParams {
    token: Option<String>,
}

fn invalid_grant(description: &str) -> Response {
    bad_request("invalid_grant", description)
}

/// 数据库出错：记日志（sqlx 的 Display 不含绑定参数，不会泄露令牌）后返回 `server_error`。
fn server_error(e: &sqlx::Error) -> Response {
    eprintln!("database error: {e}");
    oauth_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "server_error",
        "服务暂时不可用，请稍后再试",
    )
}

fn form_rejected() -> Response {
    bad_request(
        "invalid_request",
        "请求体必须是 application/x-www-form-urlencoded 表单，且参数不能重复",
    )
}

/// 新的访问令牌与刷新令牌（明文）。
fn new_tokens() -> (String, String) {
    (
        format!("{TOKEN_PREFIX}{}", random_token()),
        format!("{REFRESH_PREFIX}{}", random_token()),
    )
}

fn token_response(access: &str, refresh: &str, expires_in: i64, scope: &str) -> Response {
    Json(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": expires_in,
        "refresh_token": refresh,
        "scope": format!("{scope} offline_access"),
    }))
    .into_response()
}

/// PKCE S256：`BASE64URL-无填充(SHA256(verifier))`。
fn s256(verifier: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let hash = digest(verifier);
    let mut out = String::with_capacity(43);
    for chunk in hash.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(char::from(ALPHABET[(n >> (18 - 6 * i)) as usize & 63]));
        }
    }
    out
}

async fn find_client(s: &AppState, client_id: &str) -> sqlx::Result<Option<(i64, String)>> {
    sqlx::query_as("SELECT id, client_name FROM oauth_clients WHERE client_id = $1")
        .bind(client_id)
        .fetch_optional(&s.pool)
        .await
}

fn notify_all(s: &AppState, player_id: i64, revoked: Vec<i64>) {
    for proposal_id in revoked {
        crate::proposals::notify(s, player_id, proposal_id, "revoked");
    }
}

/// `POST /oauth/token`（表单）：授权码换令牌，或用刷新令牌轮换。
async fn token(
    State(s): State<AppState>,
    form: Result<Form<TokenParams>, FormRejection>,
) -> Response {
    let Ok(Form(p)) = form else {
        return form_rejected();
    };
    let result = match p.grant_type.as_deref() {
        Some("authorization_code") => exchange_code(&s, &p).await,
        Some("refresh_token") => refresh_grant(&s, &p).await,
        Some(_) => {
            return bad_request(
                "unsupported_grant_type",
                "只支持 authorization_code 与 refresh_token",
            );
        }
        None => return bad_request("invalid_request", "缺少 grant_type"),
    };
    result.unwrap_or_else(|e| server_error(&e))
}

/// 授权码记录（换码时原子标记为已用后取回）。
#[derive(sqlx::FromRow)]
struct CodeRow {
    client_id: i64,
    player_id: i64,
    world_id: i64,
    scope: String,
    redirect_uri: String,
    code_challenge: String,
    resource: Option<String>,
}

/// 授权码换令牌。授权码一经出示即作废（无论成败）；已用过的码再次出现时撤销由它发出的连接。
async fn exchange_code(s: &AppState, p: &TokenParams) -> sqlx::Result<Response> {
    let (Some(code), Some(redirect_uri), Some(client_id), Some(verifier)) = (
        p.code.as_deref(),
        p.redirect_uri.as_deref(),
        p.client_id.as_deref(),
        p.code_verifier.as_deref(),
    ) else {
        return Ok(bad_request(
            "invalid_request",
            "缺少 code、redirect_uri、client_id 或 code_verifier",
        ));
    };
    let Some((client_pk, client_name)) = find_client(s, client_id).await? else {
        return Ok(bad_request("invalid_client", "未知的 client_id"));
    };
    let code_hash = digest(code);
    let mut tx = s.pool.begin().await?;
    let row: Option<CodeRow> = sqlx::query_as(
        "UPDATE oauth_codes SET used_at = now()
         WHERE code_hash = $1 AND used_at IS NULL AND expires_at > now()
         RETURNING client_id, player_id, world_id, scope, redirect_uri, code_challenge, resource",
    )
    .bind(&code_hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(c) = row else {
        // 重复使用：撤销由这个码发出的连接（RFC 6749 §4.1.2）。先按主键确认码确实用过，
        // 乱写的码不去扫 agent_grants。
        let used: Option<bool> =
            sqlx::query_scalar("SELECT used_at IS NOT NULL FROM oauth_codes WHERE code_hash = $1")
                .bind(&code_hash)
                .fetch_optional(&mut *tx)
                .await?;
        let issued: Vec<(i64, i64)> = if used == Some(true) {
            sqlx::query_as(
                "SELECT id, player_id FROM agent_grants
                 WHERE oauth_code_hash = $1 AND revoked_at IS NULL FOR UPDATE",
            )
            .bind(&code_hash)
            .fetch_all(&mut *tx)
            .await?
        } else {
            Vec::new()
        };
        let mut revoked = Vec::new();
        for (id, player_id) in issued {
            revoked.push((player_id, revoke_connection(&mut tx, id).await?));
        }
        tx.commit().await?;
        for (player_id, ids) in revoked {
            notify_all(s, player_id, ids);
        }
        return Ok(invalid_grant("授权码无效、已过期或已使用"));
    };

    let iss = issuer(s);
    let resource_ok = match (c.resource.as_deref(), p.resource.as_deref()) {
        (Some(granted), requested) => requested == Some(granted),
        (None, Some(r)) => r == format!("{iss}/mcp") || r == iss,
        (None, None) => true,
    };
    let mismatch = if c.client_id != client_pk || c.world_id != s.world_id {
        Some("client_id 与授权时不同")
    } else if c.redirect_uri != redirect_uri {
        Some("redirect_uri 与授权时不同")
    } else if !(valid_challenge(verifier) && s256(verifier) == c.code_challenge) {
        Some("code_verifier 不匹配")
    } else if !resource_ok {
        Some("resource 与授权时不同")
    } else {
        None
    };
    if let Some(why) = mismatch {
        tx.commit().await?;
        return Ok(invalid_grant(why));
    }

    // 同一玩家的换码串行，保证连接上限不被并发突破。咨询锁不涉及任何行，不影响锁顺序。
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('oauth_connections:' || $1::text, 0))",
    )
    .bind(c.player_id)
    .execute(&mut *tx)
    .await?;
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM agent_grants
         WHERE world_id = $1 AND player_id = $2 AND kind = 'oauth'
           AND revoked_at IS NULL AND connection_expires_at > now()
           AND oauth_client_id <> $3",
    )
    .bind(s.world_id)
    .bind(c.player_id)
    .bind(client_pk)
    .fetch_one(&mut *tx)
    .await?;
    if active >= MAX_OAUTH_CONNECTIONS {
        tx.commit().await?;
        return Ok(invalid_grant(
            "已经连接了 10 个 AI 应用，请先到「连接 AI」里撤销一些连接再重新授权",
        ));
    }

    // 每位玩家每个客户端只保留一条连接：撤销旧的。
    let previous: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM agent_grants
         WHERE world_id = $1 AND player_id = $2 AND kind = 'oauth'
           AND oauth_client_id = $3 AND revoked_at IS NULL
         ORDER BY id FOR UPDATE",
    )
    .bind(s.world_id)
    .bind(c.player_id)
    .bind(client_pk)
    .fetch_all(&mut *tx)
    .await?;
    let mut revoked = Vec::new();
    for id in previous {
        revoked.extend(revoke_connection(&mut tx, id).await?);
    }

    let label: String = client_name.chars().take(LABEL_MAX_CHARS).collect();
    let label = match label.trim() {
        "" => DEFAULT_CLIENT_NAME,
        l => l,
    };
    let (access, refresh) = new_tokens();
    let expires_in: i64 = sqlx::query_scalar(
        "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, expires_at,
                                   kind, oauth_client_id, refresh_token_hash,
                                   connection_expires_at, oauth_code_hash)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(hours => $6),
                 'oauth', $7, $8, now() + make_interval(days => $9), $10)
         RETURNING floor(extract(epoch FROM expires_at - now()))::bigint",
    )
    .bind(s.world_id)
    .bind(c.player_id)
    .bind(&c.scope)
    .bind(label)
    .bind(digest(&access))
    .bind(ACCESS_TTL_HOURS)
    .bind(client_pk)
    .bind(digest(&refresh))
    .bind(CONNECTION_DAYS)
    .bind(&code_hash)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("UPDATE oauth_clients SET last_authorized_at = now() WHERE id = $1")
        .bind(client_pk)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    notify_all(s, c.player_id, revoked);
    Ok(token_response(&access, &refresh, expires_in, &c.scope))
}

/// 刷新：原地轮换同一行。出示的是上一个刷新令牌时，60 秒宽限内再轮换一次，超过则视为重放、撤销整条连接。
async fn refresh_grant(s: &AppState, p: &TokenParams) -> sqlx::Result<Response> {
    let (Some(presented), Some(client_id)) = (p.refresh_token.as_deref(), p.client_id.as_deref())
    else {
        return Ok(bad_request(
            "invalid_request",
            "缺少 refresh_token 或 client_id",
        ));
    };
    let Some((client_pk, _)) = find_client(s, client_id).await? else {
        return Ok(bad_request("invalid_client", "未知的 client_id"));
    };
    let hash = digest(presented);
    let mut tx = s.pool.begin().await?;
    // (id, 玩家, 范围, 当前刷新令牌摘要, 是当前刷新令牌, 在宽限内, 连接有效, 客户端)
    #[allow(clippy::type_complexity)]
    let row: Option<(i64, i64, String, Vec<u8>, bool, bool, bool, i64)> = sqlx::query_as(
        "SELECT id, player_id, scope, refresh_token_hash, refresh_token_hash = $1,
                COALESCE(refresh_rotated_at > now() - make_interval(secs => $3), false),
                revoked_at IS NULL AND connection_expires_at > now(),
                oauth_client_id
         FROM agent_grants
         WHERE world_id = $2 AND kind = 'oauth'
           AND (refresh_token_hash = $1 OR prev_refresh_token_hash = $1)
         FOR UPDATE",
    )
    .bind(&hash)
    .bind(s.world_id)
    .bind(REFRESH_GRACE_SECS)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, player_id, scope, replaced, current, in_grace, live, grant_client)) = row else {
        // 不是当前也不是上一个：若是这条连接更早作废的刷新令牌，说明令牌已外泄（例如有人在宽限内
        // 抢先用旧令牌换走了新令牌），撤销整条连接。
        // 例外：并发刷新时，A 用旧令牌换到新令牌，B 随后在宽限内用同一旧令牌再轮换，A 的新令牌就被
        // 作废了。它被宽限内的再轮换作废、且在作废后 60 秒内出示，只拒绝、不撤销，免得正常客户端
        // 把自己的连接断掉；超过 60 秒再出现仍按重放处理。
        let retired: Option<(i64, i64, bool)> = sqlx::query_as(
            "SELECT g.id, g.player_id,
                    r.by_grace AND r.retired_at > now() - make_interval(secs => $3)
             FROM oauth_retired_refresh r
             JOIN agent_grants g ON g.id = r.grant_id
             WHERE r.token_hash = $1 AND g.world_id = $2 AND g.revoked_at IS NULL
             FOR UPDATE OF g",
        )
        .bind(&hash)
        .bind(s.world_id)
        .bind(REFRESH_GRACE_SECS)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((_, _, true)) = retired {
            return Ok(invalid_grant(
                "刷新令牌已被同一连接的并发刷新替换，请使用最新的刷新令牌",
            ));
        }
        if let Some((id, player_id, _)) = retired {
            let revoked = revoke_connection(&mut tx, id).await?;
            tx.commit().await?;
            notify_all(s, player_id, revoked);
            return Ok(invalid_grant(
                "刷新令牌已被使用过，为安全起见已断开这条连接，请重新授权",
            ));
        }
        return Ok(invalid_grant("刷新令牌无效"));
    };
    if !live {
        return Ok(invalid_grant("连接已撤销或已过期，请重新授权"));
    }
    if grant_client != client_pk {
        return Ok(invalid_grant("刷新令牌不属于这个 client_id"));
    }
    if !current && !in_grace {
        let revoked = revoke_connection(&mut tx, id).await?;
        tx.commit().await?;
        notify_all(s, player_id, revoked);
        return Ok(invalid_grant(
            "刷新令牌已被使用过，为安全起见已断开这条连接，请重新授权",
        ));
    }
    // 出示的令牌成为 prev，新令牌成为当前；上一轮发出的访问令牌和刷新令牌随之失效。
    // 宽限内的再轮换不更新 refresh_rotated_at：60 秒窗口从第一次轮换离开该令牌时算起，
    // 否则偷到旧令牌的人每 60 秒内重放一次就能无限续命。
    let (access, refresh) = new_tokens();
    let expires_in: i64 = sqlx::query_scalar(
        "UPDATE agent_grants
         SET token_hash = $2, refresh_token_hash = $3, prev_refresh_token_hash = $4,
             refresh_rotated_at = CASE WHEN $6 THEN now() ELSE refresh_rotated_at END,
             expires_at = LEAST(now() + make_interval(hours => $5), connection_expires_at)
         WHERE id = $1
         RETURNING floor(extract(epoch FROM expires_at - now()))::bigint",
    )
    .bind(id)
    .bind(digest(&access))
    .bind(digest(&refresh))
    .bind(&hash)
    .bind(ACCESS_TTL_HOURS)
    .bind(current)
    .fetch_one(&mut *tx)
    .await?;
    // 记下被替换掉的当前刷新令牌：之后再有人出示它（且已不是 prev）就是重放。
    // 宽限内再轮换（出示的是 prev）作废的令牌标记 by_grace，见上方的并发例外。
    sqlx::query(
        "INSERT INTO oauth_retired_refresh (token_hash, grant_id, by_grace) VALUES ($1, $2, $3)
         ON CONFLICT (token_hash) DO NOTHING",
    )
    .bind(&replaced)
    .bind(id)
    .bind(!current)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(token_response(&access, &refresh, expires_in, &scope))
}

/// `POST /oauth/revoke`（表单 `token`、`token_type_hint?`）：刷新令牌（含已轮换作废的）或访问令牌
/// 都撤销整条连接。
/// 未知令牌也返回 200（RFC 7009 §2.2）。
async fn revoke(
    State(s): State<AppState>,
    form: Result<Form<RevokeParams>, FormRejection>,
) -> Response {
    let Ok(Form(p)) = form else {
        return form_rejected();
    };
    let Some(token) = p.token.as_deref() else {
        return bad_request("invalid_request", "缺少 token");
    };
    let result: sqlx::Result<()> = async {
        let hash = digest(token);
        let mut tx = s.pool.begin().await?;
        let found: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT id, player_id FROM agent_grants
             WHERE world_id = $2 AND kind = 'oauth' AND revoked_at IS NULL
               AND (token_hash = $1 OR refresh_token_hash = $1 OR prev_refresh_token_hash = $1
                    OR id IN (SELECT grant_id FROM oauth_retired_refresh WHERE token_hash = $1))
             ORDER BY id FOR UPDATE",
        )
        .bind(&hash)
        .bind(s.world_id)
        .fetch_all(&mut *tx)
        .await?;
        let mut revoked = Vec::new();
        for (id, player_id) in found {
            revoked.push((player_id, revoke_connection(&mut tx, id).await?));
        }
        tx.commit().await?;
        for (player_id, ids) in revoked {
            notify_all(&s, player_id, ids);
        }
        Ok(())
    }
    .await;
    match result {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => server_error(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_ignores_port_only() {
        let reg = "http://localhost:1234/callback";
        assert!(redirect_matches(reg, "http://localhost:5678/callback"));
        assert!(redirect_matches(reg, "http://localhost/callback"));
        assert!(!redirect_matches(reg, "http://localhost:5678/other"));
        assert!(!redirect_matches(reg, "http://127.0.0.1:1234/callback"));
        assert!(!redirect_matches(reg, "https://localhost:1234/callback"));
        assert!(!redirect_matches(reg, "http://localhost:1234/callback?x=1"));
        assert!(redirect_matches(
            "http://[::1]:9/cb",
            "http://[::1]:40000/cb"
        ));
    }

    #[test]
    fn non_loopback_must_match_exactly() {
        assert!(redirect_matches("https://a/cb", "https://a/cb"));
        assert!(!redirect_matches("https://a/cb", "https://a:444/cb"));
        assert!(!redirect_matches("https://a/cb", "https://a/cb2"));
        assert!(!redirect_matches("https://a/cb", "http://a/cb"));
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_redirect("http://localhost:53682/callback"));
        assert!(is_loopback_redirect("http://127.0.0.1:1/cb"));
        assert!(is_loopback_redirect("http://[::1]:9/cb"));
        assert!(!is_loopback_redirect("http://localhost.evil.com/cb"));
        assert!(!is_loopback_redirect("http://localhost:99999/cb"));
        assert!(!is_loopback_redirect("http://localhost@evil.com/cb"));
        assert!(!is_loopback_redirect("https://localhost/cb"));
        assert!(!is_loopback_redirect("http://localhost"));
        assert!(!is_loopback_redirect("http://example.com/cb"));
    }

    #[test]
    fn pkce_s256_known_value() {
        assert_eq!(
            s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r-wW1gFWFbEjXk"),
            "QPAXzUvXt1M6PoSPvd3zVqWIFgAkexF2Go_rBSZvfmg"
        );
    }

    #[test]
    fn acceptable_redirects() {
        assert!(is_acceptable_redirect("https://app.example/cb"));
        assert!(!is_acceptable_redirect("https://a/cb#x"));
        assert!(!is_acceptable_redirect("javascript:alert(1)"));
        assert!(!is_acceptable_redirect("http://example.com/cb"));
        assert!(!is_acceptable_redirect("https://u:p@a/cb"));
        assert!(!is_acceptable_redirect("https://:443/cb"));
        assert!(!is_acceptable_redirect("https:///cb"));
    }
}
