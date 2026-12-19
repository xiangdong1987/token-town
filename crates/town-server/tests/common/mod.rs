//! 集成测试共用辅助：每个测试新建独立数据库，通过后删除。

#![allow(dead_code)]

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

pub const NEEDS_DB: &str = "需要 PostgreSQL：设置 TOWN_TEST_DATABASE_URL 后加 --include-ignored";

pub struct Env {
    pub db_url: String,
    pub pool: PgPool,
    pub app: Router,
}

pub async fn boot(db_url: &str) -> (PgPool, Router) {
    let pool = town_server::connect(db_url).await.unwrap();
    let state = town_server::prepare(pool.clone(), 20261218).await.unwrap();
    (pool, town_server::app(state, None))
}

/// 测试通过后删除临时库；失败时保留以便排查。
pub async fn cleanup(env: Env) {
    env.pool.close().await;
    let admin_url = std::env::var("TOWN_TEST_DATABASE_URL").expect(NEEDS_DB);
    let admin = PgPool::connect(&admin_url).await.unwrap();
    let name = env.db_url.rsplit_once('/').unwrap().1;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {name} WITH (FORCE)"
    )))
    .execute(&admin)
    .await
    .unwrap();
}

pub async fn setup() -> Env {
    let admin_url = std::env::var("TOWN_TEST_DATABASE_URL").expect(NEEDS_DB);
    let admin = PgPool::connect(&admin_url).await.unwrap();
    let mut buf = [0u8; 6];
    getrandom::fill(&mut buf).unwrap();
    let name = format!("town_test_{}", hex::encode(buf));
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .unwrap();
    let (base, _) = admin_url.rsplit_once('/').unwrap();
    let db_url = format!("{base}/{name}");
    let (pool, app) = boot(&db_url).await;
    Env { db_url, pool, app }
}

pub struct Reply {
    pub status: StatusCode,
    pub body: Value,
    pub cookie: Option<String>,
}

pub async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    key: Option<&str>,
    body: Option<Value>,
) -> Reply {
    send(app, method, uri, cookie, None, key, body).await
}

/// 以 AI 身份调用：`authorization` 原样作为 Authorization 头（便于测试乱写的值），可同时带 cookie。
pub async fn call_auth(
    app: &Router,
    method: Method,
    uri: &str,
    authorization: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> Reply {
    send(
        app,
        method,
        uri,
        cookie,
        Some(authorization),
        Some("agent-key"),
        body,
    )
    .await
}

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    authorization: Option<&str>,
    key: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    if let Some(a) = authorization {
        req = req.header(header::AUTHORIZATION, a);
    }
    if let Some(k) = key {
        req = req.header("Idempotency-Key", k);
    }
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_owned());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    Reply {
        status,
        body,
        cookie,
    }
}

/// 兑换邀请码，返回会话 cookie。
pub async fn join(env: &Env, nickname: &str) -> String {
    let code = town_server::create_invites(&env.pool, 1)
        .await
        .unwrap()
        .remove(0);
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/invites/redeem",
        None,
        None,
        Some(json!({"code": code, "nickname": nickname})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.cookie.expect("set-cookie")
}

pub async fn settle(env: &Env, cookie: &str, key: &str) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(json!({"type": "settle"})),
    )
    .await
}

pub async fn me(env: &Env, cookie: &str) -> Value {
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/me",
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    r.body
}

pub async fn island(env: &Env, cookie: &str, id: &Value) -> Value {
    let r = call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{id}"),
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

pub async fn apply(
    env: &Env,
    cookie: &str,
    key: &str,
    island_id: &Value,
    version: i64,
    actions: Value,
) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(json!({"type": "apply", "islandId": island_id, "expectedVersion": version, "actions": actions})),
    )
    .await
}

pub fn sample_actions() -> Value {
    json!([
        {"type":"build","kind":"home","x":6,"y":9},
        {"type":"build","kind":"tree","x":7,"y":9},
        {"type":"build","kind":"shop","x":8,"y":9,"name":"Fufu Coffee","ref":"shop1"},
        {"type":"list","shopRef":"shop1","name":"橘猫拿铁","icon":"coffee","price":5,"stock":5}
    ])
}

pub async fn settle_grants(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ledger WHERE reason = 'settle'")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

/// 打开 SSE 订阅，返回响应体；处理器返回时已完成订阅。
pub async fn open_stream(env: &Env, cookie: &str) -> axum::body::Body {
    use tower::ServiceExt;
    let req = axum::http::Request::builder()
        .uri("/api/v1/stream")
        .header(axum::http::header::COOKIE, cookie)
        .body(axum::body::Body::empty())
        .unwrap();
    let res = env.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[axum::http::header::CONTENT_TYPE],
        "text/event-stream"
    );
    res.into_body()
}

/// 从 SSE 响应体读下一条事件（跳过注释心跳），返回（事件名, data）。超时返回 None。
pub async fn next_event(
    body: &mut axum::body::Body,
    buf: &mut String,
    wait: std::time::Duration,
) -> Option<(String, Value)> {
    use http_body_util::BodyExt;
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        while let Some(end) = buf.find("\n\n") {
            let block: String = buf.drain(..end + 2).collect();
            let mut name = String::from("message");
            let mut data = String::new();
            for line in block.lines() {
                if let Some(v) = line.strip_prefix("event:") {
                    name = v.trim().to_owned();
                } else if let Some(v) = line.strip_prefix("data:") {
                    data.push_str(v.trim());
                }
            }
            if !data.is_empty() {
                return Some((name, serde_json::from_str(&data).unwrap()));
            }
        }
        let frame = tokio::time::timeout_at(deadline, body.frame())
            .await
            .ok()??;
        if let Ok(bytes) = frame.unwrap().into_data() {
            buf.push_str(std::str::from_utf8(&bytes).unwrap());
        }
    }
}
