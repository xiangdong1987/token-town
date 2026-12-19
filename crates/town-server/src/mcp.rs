//! 远程 MCP 端点 `/mcp`（Streamable HTTP，无会话、JSON 响应）。
//!
//! 外层只做三件事：Origin 检查（防 DNS 重绑定）→ 只认 Bearer 的鉴权 → 交给 rmcp。
//! 工具与本地 town-mcp 是同一份 `town-tools`，调用时带着本次请求的 Bearer 回调本机 `/api/v1`，
//! 所以范围检查、提案只能本人确认等规则仍只在 REST 处理函数里实现一处。

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum_extra::extract::CookieJar;
use reqwest::Url;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use serde_json::json;
use tower::ServiceExt;
use town_tools::client::TownClient;
use town_tools::token::{TokenError, TokenSource};
use town_tools::tools::TownTools;

use crate::AppState;
use crate::agent::{Caller, current_caller};
use crate::error::ApiError;

type McpService = StreamableHttpService<TownTools, NeverSessionManager>;

/// 远程模式下工具总是用本次请求的 Bearer；这个来源只是占位，不会被用到。
struct NoToken;

impl TokenSource for NoToken {
    fn token(&self) -> Result<String, TokenError> {
        Err(TokenError::MissingBearer)
    }
}

pub(crate) fn routes(state: &AppState) -> Router<AppState> {
    let service = state
        .self_url
        .as_deref()
        .and_then(|self_url| build_service(self_url, &state.public_url));
    let handler = move |State(state): State<AppState>, req: Request| {
        let service = service.clone();
        async move { handle(state, service, req).await }
    };
    Router::new().route(
        "/mcp",
        post(handler.clone()).get(handler.clone()).delete(handler),
    )
}

/// 建 rmcp 服务：无会话（不开长连接 SSE）、JSON 响应、Host 白名单放行对外主机与本机回环。
fn build_service(self_url: &str, public_url: &str) -> Option<McpService> {
    let client = match TownClient::new(self_url, Arc::new(NoToken)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("远程 MCP 未启用：{e}");
            return None;
        }
    };
    let mut hosts = vec!["127.0.0.1".to_owned(), "localhost".to_owned()];
    if let Ok(url) = Url::parse(public_url)
        && let Some(host) = url.host_str()
    {
        // 显式端口时 host:port 与裸主机名都放行（反向代理可能改写或去掉 Host 里的端口）。
        if let Some(port) = url.port() {
            hosts.push(format!("{host}:{port}"));
        }
        if !hosts.iter().any(|h| h == host) {
            hosts.push(host.to_owned());
        }
    }
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_allowed_hosts(hosts);
    Some(StreamableHttpService::new(
        move || Ok(TownTools::per_request(client.clone())),
        Arc::new(NeverSessionManager::default()),
        config,
    ))
}

async fn handle(state: AppState, service: Option<McpService>, req: Request) -> Response {
    let public = state.public_url.trim_end_matches('/');
    if let Some(origin) = req.headers().get(header::ORIGIN)
        && !same_origin(origin, public)
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error": "forbidden_origin"})),
        )
            .into_response();
    }
    // 只认 Bearer：没有 Authorization 头时不回落到会话 cookie。
    if !req.headers().contains_key(header::AUTHORIZATION) {
        return invalid_token(public);
    }
    let jar = CookieJar::from_headers(req.headers());
    match current_caller(&state, req.headers(), &jar, true).await {
        Ok(Caller::Agent { .. }) => {}
        Ok(Caller::Browser(_)) => return invalid_token(public),
        Err(e) if e.status == StatusCode::UNAUTHORIZED => return invalid_token(public),
        Err(e) => return e.into_response(),
    }
    let Some(service) = service else {
        return ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "MCP_UNAVAILABLE",
            "远程 MCP 暂时不可用",
        )
        .into_response();
    };
    match service.oneshot(req).await {
        Ok(res) => res.map(axum::body::Body::new),
        Err(never) => match never {},
    }
}

/// `Origin` 与对外地址同源（协议、主机、端口都相同）。无法解析的值（含 `null`）不算。
fn same_origin(origin: &HeaderValue, public: &str) -> bool {
    let parse = |s: &str| Url::parse(s).ok().map(|u| u.origin());
    match (origin.to_str().ok().and_then(parse), parse(public)) {
        (Some(a), Some(b)) => a.is_tuple() && a == b,
        _ => false,
    }
}

/// 401：`{error: "invalid_token"}`，`WWW-Authenticate` 指向受保护资源元数据，客户端据此发起授权。
fn invalid_token(public: &str) -> Response {
    let mut res = (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": "invalid_token"})),
    )
        .into_response();
    let challenge =
        format!("Bearer resource_metadata=\"{public}/.well-known/oauth-protected-resource/mcp\"");
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        res.headers_mut().insert(header::WWW_AUTHENTICATE, value);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_must_match_public_url() {
        let o = |s: &'static str| HeaderValue::from_static(s);
        assert!(same_origin(
            &o("https://town.example.com"),
            "https://town.example.com"
        ));
        assert!(same_origin(
            &o("https://town.example.com:443"),
            "https://town.example.com"
        ));
        assert!(same_origin(
            &o("http://127.0.0.1:8081"),
            "http://127.0.0.1:8081"
        ));
        for bad in [
            "https://evil.example",
            "http://town.example.com",
            "https://town.example.com:8443",
            "null",
            "garbage",
        ] {
            assert!(!same_origin(&o(bad), "https://town.example.com"), "{bad}");
        }
    }

    #[test]
    fn allowed_hosts_include_public_host_with_port() {
        let svc = build_service("http://127.0.0.1:1", "https://town.example.com").unwrap();
        assert_eq!(
            svc.config.allowed_hosts,
            ["127.0.0.1", "localhost", "town.example.com"]
        );
        let svc = build_service("http://127.0.0.1:1", "http://127.0.0.1:8081").unwrap();
        assert_eq!(
            svc.config.allowed_hosts,
            ["127.0.0.1", "localhost", "127.0.0.1:8081"]
        );
        let svc = build_service("http://127.0.0.1:1", "https://town.example.com:8443").unwrap();
        assert_eq!(
            svc.config.allowed_hosts,
            [
                "127.0.0.1",
                "localhost",
                "town.example.com:8443",
                "town.example.com"
            ]
        );
        assert!(!svc.config.legacy_session_mode);
        assert!(svc.config.json_response);
        assert!(build_service("http://town.example.com", "https://x").is_none());
    }
}
