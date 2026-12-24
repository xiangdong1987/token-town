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
    boot_with(db_url, None).await
}

/// 同 [`boot`]，可注入 GitHub 配置（指向测试里的假 GitHub）。
pub async fn boot_with(
    db_url: &str,
    github: Option<town_server::GithubConfig>,
) -> (PgPool, Router) {
    boot_full(db_url, github, None).await
}

/// 同 [`boot_with`]，可覆盖对外地址 `public_url`（默认 `http://127.0.0.1:8080`）。
pub async fn boot_full(
    db_url: &str,
    github: Option<town_server::GithubConfig>,
    public_url: Option<&str>,
) -> (PgPool, Router) {
    let pool = town_server::connect(db_url).await.unwrap();
    let mut state = town_server::prepare(pool.clone(), 20261218).await.unwrap();
    state.github = github;
    if let Some(u) = public_url {
        state.public_url = u.to_owned();
    }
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
    setup_with(None).await
}

/// 新建临时库并启动服务，同时启用 GitHub 登录（配置指向 `github`）。
pub async fn setup_github(github: &FakeGithub) -> Env {
    setup_with(Some(github.config())).await
}

pub async fn setup_with(github: Option<town_server::GithubConfig>) -> Env {
    setup_full(github, None).await
}

/// 新建临时库并启动服务，打开奇观提交开关（`TOWN_WONDERS=1`）。
pub async fn setup_wonders() -> Env {
    let db_url = create_db().await;
    let pool = town_server::connect(&db_url).await.unwrap();
    let mut state = town_server::prepare(pool.clone(), 20261218).await.unwrap();
    state.wonders_open = true;
    let app = town_server::app(state, None);
    Env { db_url, pool, app }
}

/// 启用假 GitHub 并按 `signup` 设置开放注册。
pub async fn setup_signup(github: &FakeGithub, signup: Option<town_server::OpenSignup>) -> Env {
    let db_url = create_db().await;
    let pool = town_server::connect(&db_url).await.unwrap();
    let mut state = town_server::prepare(pool.clone(), 20261218).await.unwrap();
    state.github = Some(github.config());
    state.open_signup = signup;
    let app = town_server::app(state, None);
    Env { db_url, pool, app }
}

/// 新建临时库并启动服务，对外地址设为 `public_url`。
pub async fn setup_public(public_url: &str) -> Env {
    setup_full(None, Some(public_url)).await
}

async fn setup_full(github: Option<town_server::GithubConfig>, public_url: Option<&str>) -> Env {
    let db_url = create_db().await;
    let (pool, app) = boot_full(&db_url, github, public_url).await;
    Env { db_url, pool, app }
}

/// 新建独立的临时库，返回它的连接地址。
async fn create_db() -> String {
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
    format!("{base}/{name}")
}

/// 真正监听端口的服务（远程 MCP 要回调本机，必须走真实 HTTP）。
pub struct Served {
    pub env: Env,
    /// 实际监听地址 `http://127.0.0.1:<端口>`。
    pub base: String,
    server: tokio::task::JoinHandle<()>,
}

/// 新建临时库，在 127.0.0.1 随机端口启动服务；`self_url` 为实际监听地址，
/// `public_url` 给出时用它，否则也是实际监听地址。`env.app` 是同一份状态的路由，可直接 oneshot。
pub async fn setup_served(public_url: Option<&str>) -> Served {
    let db_url = create_db().await;
    let pool = town_server::connect(&db_url).await.unwrap();
    let mut state = town_server::prepare(pool.clone(), 20261218).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    state.public_url = public_url.unwrap_or(&base).to_owned();
    state.self_url = Some(base.clone());
    let app = town_server::app(state, None);
    let serving = app.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, serving).await.unwrap();
    });
    Served {
        env: Env { db_url, pool, app },
        base,
        server,
    }
}

pub async fn cleanup_served(served: Served) {
    served.server.abort();
    cleanup(served.env).await;
}

pub struct Reply {
    pub status: StatusCode,
    pub body: Value,
    pub cookie: Option<String>,
    pub headers: axum::http::HeaderMap,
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
    let headers = res.headers().clone();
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
        headers,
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

/// `application/x-www-form-urlencoded` POST（OAuth 令牌端点等）。
pub async fn form(env: &Env, uri: &str, pairs: &[(&str, &str)]) -> Reply {
    let encoded = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", pct(k), pct(v)))
        .collect::<Vec<_>>()
        .join("&");
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(encoded))
        .unwrap();
    let res = env.app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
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
        headers,
    }
}

pub fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// 动态注册一个公共客户端，返回 client_id。
pub async fn register_client(env: &Env, redirect: &str) -> String {
    let r = call(
        &env.app,
        Method::POST,
        "/oauth/register",
        None,
        None,
        Some(json!({"redirect_uris": [redirect], "client_name": "测试客户端"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body["client_id"].as_str().unwrap().to_owned()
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

// ---------- OAuth 授权流程 ----------

pub const CHALLENGE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
pub const REDIRECT: &str = "http://localhost:1234/callback";

pub fn authorize_query(client: &str, redirect: &str, extra: &[(&str, &str)]) -> String {
    let mut pairs = vec![
        ("response_type", "code"),
        ("client_id", client),
        ("redirect_uri", redirect),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
    ];
    for (k, v) in extra {
        pairs.retain(|(pk, _)| pk != k);
        pairs.push((k, v));
    }
    pairs
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={}", pct(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub async fn authorize(env: &Env, cookie: Option<&str>, query: &str) -> Reply {
    call(
        &env.app,
        Method::GET,
        &format!("/api/v1/oauth/authorize?{query}"),
        cookie,
        None,
        None,
    )
    .await
}

pub async fn consent(
    env: &Env,
    cookie: &str,
    params: serde_json::Value,
    scope: &str,
    decision: &str,
) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/oauth/authorize",
        Some(cookie),
        None,
        Some(json!({"params": params, "scope": scope, "decision": decision})),
    )
    .await
}

pub fn params(client: &str, redirect: &str, state: Option<&str>) -> serde_json::Value {
    let mut p = json!({
        "response_type": "code",
        "client_id": client,
        "redirect_uri": redirect,
        "code_challenge": CHALLENGE,
        "code_challenge_method": "S256",
    });
    if let Some(st) = state {
        p["state"] = json!(st);
    }
    p
}

pub fn url_param(url: &str, name: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

/// 一对 verifier 与它的 S256 challenge（`BASE64URL-无填充(SHA256(verifier))`）。
pub const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r-wW1gFWFbEjXk";
pub const VERIFIER_CHALLENGE: &str = "QPAXzUvXt1M6PoSPvd3zVqWIFgAkexF2Go_rBSZvfmg";

/// 走授权确认接口拿一个授权码，返回（授权码, verifier）。`extra` 合并进请求参数。
pub async fn authorize_with(
    env: &Env,
    cookie: &str,
    client: &str,
    scope: &str,
    extra: serde_json::Value,
) -> (String, String) {
    let mut p = params(client, REDIRECT, None);
    p["code_challenge"] = json!(VERIFIER_CHALLENGE);
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    let r = consent(env, cookie, p, scope, "allow").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let to = r.body["redirect"].as_str().unwrap();
    (url_param(to, "code").unwrap(), VERIFIER.to_owned())
}

pub async fn authorize_code(
    env: &Env,
    cookie: &str,
    client: &str,
    scope: &str,
) -> (String, String) {
    authorize_with(env, cookie, client, scope, json!({})).await
}

pub async fn exchange_with(env: &Env, pairs: &[(&str, &str)]) -> Reply {
    let mut all = vec![("grant_type", "authorization_code")];
    all.extend_from_slice(pairs);
    form(env, "/oauth/token", &all).await
}

pub async fn exchange(env: &Env, code: &str, client: &str, verifier: &str) -> Reply {
    exchange_with(
        env,
        &[
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("client_id", client),
            ("code_verifier", verifier),
        ],
    )
    .await
}

pub async fn refresh(env: &Env, token: &str, client: &str) -> Reply {
    form(
        env,
        "/oauth/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", token),
            ("client_id", client),
        ],
    )
    .await
}

/// 授权并换到令牌，返回令牌响应体。
pub async fn connect(env: &Env, cookie: &str, client: &str, scope: &str) -> serde_json::Value {
    let (code, verifier) = authorize_code(env, cookie, client, scope).await;
    let r = exchange(env, &code, client, &verifier).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

pub fn tok(body: &serde_json::Value, key: &str) -> String {
    body[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key}: {body}"))
        .to_owned()
}

// ---------- 假 GitHub ----------

pub const FAKE_CLIENT_ID: &str = "fake-client-id";
pub const FAKE_CLIENT_SECRET: &str = "fake-client-secret-XYZ";
pub const FAKE_PUBLIC_URL: &str = "http://town.test";

#[derive(Default)]
struct FakeState {
    /// 授权码 → GitHub 用户（id, login）；换一次就作废，和真 GitHub 一样。
    codes: std::collections::HashMap<String, (i64, String)>,
    /// 访问令牌 → GitHub 用户。
    tokens: std::collections::HashMap<String, (i64, String)>,
    /// 为真时换令牌接口返回 500 和非 JSON。
    fail_exchange: bool,
    /// 收到的换令牌请求数。
    exchanges: usize,
    /// 公开资料 `GET /users/{login}`：login → id。
    profiles: std::collections::HashMap<String, i64>,
    /// `GET /user` 返回的 created_at：login → 值（None 表示不返回这个字段）。没登记的用默认的老账号时间。
    created: std::collections::HashMap<String, Option<String>>,
}

/// 假 GitHub 用户默认的注册时间：足够老，不受开放注册的年龄限制。
pub const FAKE_CREATED_AT: &str = "2015-01-01T00:00:00Z";

/// 本地假 GitHub：`POST /login/oauth/access_token` 按授权码返回令牌或错误，`GET /user` 按令牌返回用户。
#[derive(Clone)]
pub struct FakeGithub {
    pub base: String,
    state: std::sync::Arc<std::sync::Mutex<FakeState>>,
}

impl FakeGithub {
    pub async fn start() -> Self {
        use axum::extract::State;
        use axum::http::HeaderMap;
        use axum::response::IntoResponse;
        use axum::routing::{get, post};

        type Shared = std::sync::Arc<std::sync::Mutex<FakeState>>;

        async fn exchange(
            State(s): State<Shared>,
            headers: HeaderMap,
            axum::Json(body): axum::Json<Value>,
        ) -> axum::response::Response {
            let mut s = s.lock().unwrap();
            s.exchanges += 1;
            if s.fail_exchange {
                return (StatusCode::INTERNAL_SERVER_ERROR, "<html>boom</html>").into_response();
            }
            assert_eq!(headers["accept"], "application/json");
            if body["client_id"] != FAKE_CLIENT_ID || body["client_secret"] != FAKE_CLIENT_SECRET {
                return axum::Json(json!({"error": "incorrect_client_credentials"}))
                    .into_response();
            }
            assert_eq!(
                body["redirect_uri"],
                format!("{FAKE_PUBLIC_URL}/auth/github/callback")
            );
            let code = body["code"].as_str().unwrap_or_default().to_owned();
            match s.codes.remove(&code) {
                Some(user) => {
                    let token = format!("gho_token_for_{code}");
                    s.tokens.insert(token.clone(), user);
                    axum::Json(json!({"access_token": token, "token_type": "bearer", "scope": ""}))
                        .into_response()
                }
                None => axum::Json(json!({"error": "bad_verification_code"})).into_response(),
            }
        }

        async fn user(State(s): State<Shared>, headers: HeaderMap) -> axum::response::Response {
            let s = s.lock().unwrap();
            let token = headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .unwrap_or_default();
            assert!(headers.contains_key("user-agent"));
            match s.tokens.get(token) {
                Some((id, login)) => {
                    let mut body = json!({"id": id, "login": login});
                    match s.created.get(login) {
                        Some(Some(v)) => body["created_at"] = json!(v),
                        Some(None) => {}
                        None => body["created_at"] = json!(FAKE_CREATED_AT),
                    }
                    axum::Json(body).into_response()
                }
                None => (
                    StatusCode::UNAUTHORIZED,
                    axum::Json(json!({"message": "Bad credentials"})),
                )
                    .into_response(),
            }
        }

        async fn profile(
            State(s): State<Shared>,
            headers: HeaderMap,
            axum::extract::Path(login): axum::extract::Path<String>,
        ) -> axum::response::Response {
            let s = s.lock().unwrap();
            assert!(headers.contains_key("user-agent"));
            assert!(!headers.contains_key("authorization"));
            match s.profiles.get(&login) {
                Some(id) => axum::Json(json!({"id": id, "login": login})).into_response(),
                None => (
                    StatusCode::NOT_FOUND,
                    axum::Json(json!({"message": "Not Found"})),
                )
                    .into_response(),
            }
        }

        let state: Shared = Default::default();
        let app = axum::Router::new()
            .route("/login/oauth/access_token", post(exchange))
            .route("/user", get(user))
            .route("/users/{login}", get(profile))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        FakeGithub {
            base: format!("http://{addr}"),
            state,
        }
    }

    /// GitHub 授权后会发给回调的授权码：换令牌后读到用户 (id, login)。
    pub fn grant(&self, code: &str, id: i64, login: &str) {
        self.state
            .lock()
            .unwrap()
            .codes
            .insert(code.to_owned(), (id, login.to_owned()));
    }

    /// 登记一份公开资料，供 `GET /users/{login}` 返回。
    pub fn profile(&self, id: i64, login: &str) {
        self.state
            .lock()
            .unwrap()
            .profiles
            .insert(login.to_owned(), id);
    }

    /// 设定某个用户 `GET /user` 返回的 created_at；None 表示不返回这个字段。
    pub fn created_at(&self, login: &str, value: Option<&str>) {
        self.state
            .lock()
            .unwrap()
            .created
            .insert(login.to_owned(), value.map(str::to_owned));
    }

    pub fn fail_exchange(&self, fail: bool) {
        self.state.lock().unwrap().fail_exchange = fail;
    }

    pub fn exchanges(&self) -> usize {
        self.state.lock().unwrap().exchanges
    }

    pub fn config(&self) -> town_server::GithubConfig {
        town_server::GithubConfig {
            client_id: FAKE_CLIENT_ID.to_owned(),
            client_secret: FAKE_CLIENT_SECRET.to_owned(),
            oauth_base: self.base.clone(),
            api_base: self.base.clone(),
            callback_url: format!("{FAKE_PUBLIC_URL}/auth/github/callback"),
        }
    }
}

/// 浏览器式 GET：带若干 cookie（`名=值`），返回状态、Location 与全部 Set-Cookie 原文。
pub struct Nav {
    pub status: StatusCode,
    pub location: Option<String>,
    pub set_cookies: Vec<String>,
}

impl Nav {
    /// 名为 `name` 的 Set-Cookie 的 `名=值` 部分。
    pub fn cookie(&self, name: &str) -> Option<String> {
        self.set_cookies
            .iter()
            .map(|c| c.split(';').next().unwrap().to_owned())
            .find(|c| c.starts_with(&format!("{name}=")))
    }

    /// 完整的 Set-Cookie 原文。
    pub fn raw_cookie(&self, name: &str) -> Option<&str> {
        self.set_cookies
            .iter()
            .find(|c| c.starts_with(&format!("{name}=")))
            .map(String::as_str)
    }

    pub fn location(&self) -> &str {
        self.location.as_deref().expect("Location")
    }
}

pub async fn navigate(app: &Router, uri: &str, cookies: &[&str]) -> Nav {
    let mut req = Request::builder().method(Method::GET).uri(uri);
    if !cookies.is_empty() {
        req = req.header(header::COOKIE, cookies.join("; "));
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    Nav {
        status: res.status(),
        location: res
            .headers()
            .get(header::LOCATION)
            .map(|v| v.to_str().unwrap().to_owned()),
        set_cookies: res
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect(),
    }
}
