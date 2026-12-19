//! 远程 MCP 的 OAuth：授权服务器元数据（RFC 8414 / RFC 9728）与动态客户端注册（RFC 7591）。
//!
//! 这里的错误按 RFC 6749/7591 返回 `{error, error_description}`，不用游戏的 `{code, message}`。

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::agent::{Caller, current_caller};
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

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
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
        .route("/oauth/register", post(register))
        .route(
            "/api/v1/oauth/authorize",
            get(authorize_get).post(authorize_post),
        )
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
    if result.is_err() {
        return oauth_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "服务暂时不可用，请稍后再试",
        );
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

/// 回调地址加上查询参数。`state` 为空时不带。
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
        if let Some(st) = state.filter(|st| !st.is_empty()) {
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
    tx.commit().await?;
    let redirect = redirect_with(&c.redirect, &[("code", &code)], state, iss);
    Ok(Json(json!({ "redirect": redirect })))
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
