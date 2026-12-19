//! 远程 MCP 的 OAuth：授权服务器元数据（RFC 8414 / RFC 9728）与动态客户端注册（RFC 7591）。
//!
//! 这里的错误按 RFC 6749/7591 返回 `{error, error_description}`，不用游戏的 `{code, message}`。

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};

use crate::AppState;
use crate::auth::random_token;

const MAX_REDIRECT_URIS: usize = 5;
const CLIENT_NAME_MAX_CHARS: usize = 64;
const DEFAULT_CLIENT_NAME: &str = "未命名的 AI 客户端";
/// 从未授权的客户端注册超过这么久后，在下一次注册时清理。
const STALE_CLIENT_HOURS: i32 = 24;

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
// 授权端点（下一个任务）才会调用；届时去掉这个 allow。
#[allow(dead_code)]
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
    }
}
