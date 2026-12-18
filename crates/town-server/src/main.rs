//! Token Town 权威服务端。M0 只提供健康检查，验证 workspace 与依赖可构建。

use axum::{Json, Router, routing::get};
use serde_json::{Value, json};

/// 默认只监听本机；可用 TOWN_ADDR 覆盖。
const DEFAULT_ADDR: &str = "127.0.0.1:8080";

fn app() -> Router {
    Router::new().route("/api/v1/health", get(health))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "rulesVersion": town_core::RULES_VERSION }))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = std::env::var("TOWN_ADDR").unwrap_or_else(|_| DEFAULT_ADDR.to_owned());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("town-server listening on http://{addr}");
    axum::serve(listener, app()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_reports_ok_and_rules_version() {
        let response = app()
            .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "status": "ok", "rulesVersion": town_core::RULES_VERSION })
        );
    }
}
