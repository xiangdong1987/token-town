//! 远程 MCP 的 OAuth：元数据、动态注册、凭据类型约束。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

async fn register(env: &Env, body: serde_json::Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/oauth/register",
        None,
        None,
        Some(body),
    )
    .await
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn metadata_is_derived_from_public_url() {
    let env = setup_public("https://town.example.com").await;
    for uri in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        let pr = call(&env.app, Method::GET, uri, None, None, None).await;
        assert_eq!(pr.status, StatusCode::OK, "{}", pr.body);
        assert_eq!(pr.body["resource"], "https://town.example.com/mcp");
        assert_eq!(
            pr.body["authorization_servers"],
            json!(["https://town.example.com"])
        );
        assert_eq!(pr.body["scopes_supported"], json!(["read", "propose"]));
        assert_eq!(pr.body["bearer_methods_supported"], json!(["header"]));
    }
    let asm = call(
        &env.app,
        Method::GET,
        "/.well-known/oauth-authorization-server",
        None,
        None,
        None,
    )
    .await;
    let b = &asm.body;
    assert_eq!(b["issuer"], "https://town.example.com");
    assert_eq!(
        b["authorization_endpoint"],
        "https://town.example.com/oauth/authorize"
    );
    assert_eq!(b["token_endpoint"], "https://town.example.com/oauth/token");
    assert_eq!(
        b["registration_endpoint"],
        "https://town.example.com/oauth/register"
    );
    assert_eq!(
        b["revocation_endpoint"],
        "https://town.example.com/oauth/revoke"
    );
    assert_eq!(b["response_types_supported"], json!(["code"]));
    assert_eq!(
        b["grant_types_supported"],
        json!(["authorization_code", "refresh_token"])
    );
    assert_eq!(b["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(b["token_endpoint_auth_methods_supported"], json!(["none"]));
    assert_eq!(
        b["scopes_supported"],
        json!(["read", "propose", "offline_access"])
    );
    assert_eq!(b["authorization_response_iss_parameter_supported"], true);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn metadata_trims_trailing_slash_of_public_url() {
    let env = setup_public("https://town.example.com/").await;
    let pr = call(
        &env.app,
        Method::GET,
        "/.well-known/oauth-protected-resource",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(pr.body["resource"], "https://town.example.com/mcp");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn register_accepts_loopback_any_port_and_https_only() {
    let env = setup().await;
    for ok in [
        "http://localhost:53682/callback",
        "http://127.0.0.1:1/cb",
        "http://[::1]:9/cb",
        "https://app.example/cb",
    ] {
        let r = register(&env, json!({"redirect_uris": [ok]})).await;
        assert_eq!(r.status, StatusCode::CREATED, "{ok}: {}", r.body);
        assert_eq!(r.body["client_id"].as_str().unwrap().len(), 64);
        assert_eq!(r.body["redirect_uris"], json!([ok]));
        assert_eq!(r.body["token_endpoint_auth_method"], "none");
    }
    let six: Vec<String> = (0..6).map(|i| format!("https://a.example/{i}")).collect();
    for bad in [
        json!(["http://example.com/cb"]),
        json!(["javascript:alert(1)"]),
        json!(["https://a/cb#x"]),
        json!(["https://:443/cb"]),
        json!([format!("https://a.example/{}", "x".repeat(2048))]),
        json!([]),
        json!(six),
    ] {
        let r = register(&env, json!({"redirect_uris": bad})).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.body);
        assert_eq!(r.body["error"], "invalid_redirect_uri", "{bad}");
        assert!(r.body["error_description"].is_string());
    }
    let r = register(
        &env,
        json!({"redirect_uris": ["https://a/cb"], "token_endpoint_auth_method": "client_secret_basic"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.body["error"], "invalid_client_metadata");

    let long: String = "名".repeat(70);
    let r = register(
        &env,
        json!({"redirect_uris": ["https://a/cb"], "client_name": long}),
    )
    .await;
    assert_eq!(r.body["client_name"], "名".repeat(64));
    let r = register(&env, json!({"redirect_uris": ["https://a/cb"]})).await;
    assert_eq!(r.body["client_name"], "未命名的 AI 客户端");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn stale_unused_clients_are_cleaned_on_register() {
    let env = setup().await;
    let a = register_client(&env, "https://a.example/cb").await;
    let kept = register_client(&env, "https://k.example/cb").await;
    sqlx::query("UPDATE oauth_clients SET created_at = now() - interval '25 hours'")
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE oauth_clients SET last_authorized_at = now() - interval '2 hours' WHERE client_id = $1",
    )
    .bind(&kept)
    .execute(&env.pool)
    .await
    .unwrap();
    let b = register_client(&env, "https://b.example/cb").await;
    let ids: Vec<String> = sqlx::query_scalar("SELECT client_id FROM oauth_clients")
        .fetch_all(&env.pool)
        .await
        .unwrap();
    assert!(!ids.contains(&a), "未授权且过期的客户端应被清理");
    assert!(ids.contains(&kept));
    assert!(ids.contains(&b));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn grant_kind_constraints() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let player = me(&env, &cookie).await["player"]["id"].as_i64().unwrap();
    let client = register_client(&env, "https://a.example/cb").await;
    let client_pk: i64 = sqlx::query_scalar("SELECT id FROM oauth_clients WHERE client_id = $1")
        .bind(&client)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let world: i64 = sqlx::query_scalar("SELECT id FROM worlds LIMIT 1")
        .fetch_one(&env.pool)
        .await
        .unwrap();

    let manual = |days: i32| {
        sqlx::query(
            "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, created_at, expires_at)
             VALUES ($1, $2, 'read', 'm', $3, now(), now() + make_interval(days => $4))",
        )
        .bind(world)
        .bind(player)
        .bind(vec![days as u8; 32])
        .bind(days)
    };
    assert!(manual(7).execute(&env.pool).await.is_ok());
    assert!(
        manual(8).execute(&env.pool).await.is_err(),
        "手动凭据最长 7 天"
    );

    let oauth = |hash: u8, conn_days: i32, refresh: Option<Vec<u8>>| {
        sqlx::query(
            "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, created_at, expires_at,
                                       kind, oauth_client_id, refresh_token_hash, connection_expires_at)
             VALUES ($1, $2, 'read', 'o', $3, now(), now() + interval '1 day',
                     'oauth', $4, $5, now() + make_interval(days => $6))",
        )
        .bind(world)
        .bind(player)
        .bind(vec![hash; 32])
        .bind(client_pk)
        .bind(refresh)
        .bind(conn_days)
    };
    assert!(
        oauth(100, 30, Some(vec![1; 32]))
            .execute(&env.pool)
            .await
            .is_ok()
    );
    assert!(
        oauth(101, 31, Some(vec![2; 32]))
            .execute(&env.pool)
            .await
            .is_err(),
        "oauth 连接最长 30 天"
    );
    assert!(
        oauth(102, 30, None).execute(&env.pool).await.is_err(),
        "oauth 行必须有刷新令牌摘要"
    );
    // 访问令牌不得晚于连接到期。
    assert!(
        oauth(103, 0, Some(vec![3; 32]))
            .execute(&env.pool)
            .await
            .is_err(),
        "expires_at 不得晚于 connection_expires_at"
    );
    // 旧的 7 天 CHECK 已被拆掉：oauth 行的访问令牌只受连接到期约束。
    assert!(
        sqlx::query(
            "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, created_at, expires_at,
                                       kind, oauth_client_id, refresh_token_hash, connection_expires_at)
             VALUES ($1, $2, 'read', 'o', $3, now(), now() + interval '10 days',
                     'oauth', $4, $5, now() + interval '30 days')",
        )
        .bind(world)
        .bind(player)
        .bind(vec![110u8; 32])
        .bind(client_pk)
        .bind(vec![11u8; 32])
        .execute(&env.pool)
        .await
        .is_ok()
    );
    // manual 行不得带 oauth 列。
    assert!(
        sqlx::query(
            "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, expires_at, oauth_client_id)
             VALUES ($1, $2, 'read', 'x', $3, now() + interval '1 day', $4)",
        )
        .bind(world)
        .bind(player)
        .bind(vec![9u8; 32])
        .bind(client_pk)
        .execute(&env.pool)
        .await
        .is_err()
    );

    // 现有手动创建凭据接口仍然可用。
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/agent-grants",
        Some(&cookie),
        None,
        Some(json!({"scope": "read", "label": "旧接口"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let kind: String = sqlx::query_scalar("SELECT kind FROM agent_grants WHERE label = '旧接口'")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(kind, "manual");
    cleanup(env).await;
}

// ---------- 授权确认接口 ----------

const CHALLENGE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const REDIRECT: &str = "http://localhost:1234/callback";

fn authorize_query(client: &str, redirect: &str, extra: &[(&str, &str)]) -> String {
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

async fn authorize(env: &Env, cookie: Option<&str>, query: &str) -> Reply {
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

async fn consent(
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

fn params(client: &str, redirect: &str, state: Option<&str>) -> serde_json::Value {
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

fn url_param(url: &str, name: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn authorize_rejects_unknown_client_without_redirect() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let r = authorize(&env, Some(&cookie), &authorize_query("nope", REDIRECT, &[])).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    assert_eq!(r.body["code"], "OAUTH_CLIENT_INVALID");
    assert!(r.body.get("redirect").is_none(), "{}", r.body);
    // 不登录也一样先判 client，错误页不依赖登录。
    let r = authorize(&env, None, &authorize_query("nope", REDIRECT, &[])).await;
    assert_eq!(r.body["code"], "OAUTH_CLIENT_INVALID");
    let r = consent(
        &env,
        &cookie,
        params("nope", REDIRECT, None),
        "read",
        "allow",
    )
    .await;
    assert_eq!(r.body["code"], "OAUTH_CLIENT_INVALID");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn authorize_rejects_mismatched_redirect_without_redirect() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, "http://localhost:1234/callback").await;
    let other = "http://localhost:1234/other";
    let r = authorize(&env, Some(&cookie), &authorize_query(&client, other, &[])).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    assert_eq!(r.body["code"], "OAUTH_CLIENT_INVALID");
    assert!(r.body.get("redirect").is_none());
    let r = consent(&env, &cookie, params(&client, other, None), "read", "allow").await;
    assert_eq!(r.body["code"], "OAUTH_CLIENT_INVALID");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth_codes")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn authorize_accepts_other_loopback_port() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, "http://localhost:1234/callback").await;
    let r = authorize(
        &env,
        Some(&cookie),
        &authorize_query(&client, "http://localhost:5678/callback", &[]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["clientName"], "测试客户端");
    assert_eq!(r.body["redirectHost"], "localhost");
    assert_eq!(r.body["nickname"], "阿木");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn authorize_param_errors_redirect_with_error() {
    let env = setup_public("https://town.example.com").await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    for extra in [
        ("code_challenge", ""),
        ("code_challenge_method", "plain"),
        ("response_type", "token"),
        ("resource", "https://evil.example/mcp"),
    ] {
        let q = authorize_query(&client, REDIRECT, &[extra, ("state", "xyz")]);
        let r = authorize(&env, Some(&cookie), &q).await;
        assert_eq!(r.status, StatusCode::OK, "{extra:?}: {}", r.body);
        let to = r.body["redirect"]
            .as_str()
            .unwrap_or_else(|| panic!("{extra:?}: {}", r.body));
        assert!(to.starts_with(&format!("{REDIRECT}?")), "{to}");
        assert_eq!(url_param(to, "error").unwrap(), "invalid_request", "{to}");
        assert!(url_param(to, "error_description").is_some());
        assert_eq!(url_param(to, "state").unwrap(), "xyz");
        assert_eq!(url_param(to, "iss").unwrap(), "https://town.example.com");
    }
    // resource 是 <P>/mcp 或 <P> 都行。
    for ok in ["https://town.example.com/mcp", "https://town.example.com"] {
        let q = authorize_query(&client, REDIRECT, &[("resource", ok)]);
        let r = authorize(&env, Some(&cookie), &q).await;
        assert_eq!(r.body["clientName"], "测试客户端", "{ok}: {}", r.body);
    }
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn authorize_requires_browser_session() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let q = authorize_query(&client, REDIRECT, &[]);
    let r = authorize(&env, None, &q).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["code"], "UNAUTHORIZED");
    let bearer = format!("Bearer tt_{}", "0".repeat(64));
    for c in [None, Some(cookie.as_str())] {
        let r = call_auth(
            &env.app,
            Method::GET,
            &format!("/api/v1/oauth/authorize?{q}"),
            &bearer,
            c,
            None,
        )
        .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
        assert_eq!(r.body["code"], "AGENT_NOT_ALLOWED");
    }
    let body =
        json!({"params": params(&client, REDIRECT, None), "scope": "read", "decision": "allow"});
    let r = call_auth(
        &env.app,
        Method::POST,
        "/api/v1/oauth/authorize",
        &bearer,
        Some(&cookie),
        Some(body.clone()),
    )
    .await;
    assert_eq!(r.body["code"], "AGENT_NOT_ALLOWED");
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/oauth/authorize",
        None,
        None,
        Some(body),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["code"], "UNAUTHORIZED");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn authorize_default_scope() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    for (scope, want) in [
        ("", "propose"),
        ("propose offline_access", "propose"),
        ("read propose", "propose"),
        ("offline_access", "propose"),
        ("read", "read"),
        ("read offline_access", "read"),
    ] {
        let q = authorize_query(&client, REDIRECT, &[("scope", scope)]);
        let r = authorize(&env, Some(&cookie), &q).await;
        assert_eq!(r.body["defaultScope"], want, "scope={scope:?}: {}", r.body);
    }
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn consent_allow_issues_code_and_deny_returns_access_denied() {
    let env = setup_public("https://town.example.com").await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    // 注册时为 NULL，授权后记上时间（否则 24 小时后的清理会撞外键）。
    let authorized = || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT last_authorized_at IS NOT NULL FROM oauth_clients WHERE client_id = $1",
        )
        .bind(&client)
        .fetch_one(&env.pool)
        .await
        .unwrap()
    };

    let p = params(&client, "http://localhost:5678/callback", Some("a b&c=d"));
    let r = consent(&env, &cookie, p.clone(), "read", "deny").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let to = r.body["redirect"].as_str().unwrap();
    assert!(to.starts_with("http://localhost:5678/callback?"), "{to}");
    assert_eq!(url_param(to, "error").unwrap(), "access_denied");
    assert_eq!(url_param(to, "state").unwrap(), "a b&c=d");
    assert_eq!(url_param(to, "iss").unwrap(), "https://town.example.com");
    assert!(!authorized().await, "拒绝不算授权过");

    let r = consent(&env, &cookie, p, "propose", "allow").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let to = r.body["redirect"].as_str().unwrap();
    assert!(to.starts_with("http://localhost:5678/callback?"), "{to}");
    let code = url_param(to, "code").unwrap();
    assert!(code.starts_with("ttc_") && code.len() == 68, "{code}");
    assert!(code[4..].chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(url_param(to, "state").unwrap(), "a b&c=d");
    assert_eq!(url_param(to, "iss").unwrap(), "https://town.example.com");
    assert!(authorized().await);

    // 库里只有摘要：摘要对得上，明文不在任何地方。
    let (scope, uri, challenge, secs): (String, String, String, f64) = sqlx::query_as(
        "SELECT scope, redirect_uri, code_challenge, extract(epoch FROM expires_at - now())::float8
         FROM oauth_codes WHERE code_hash = $1 AND used_at IS NULL",
    )
    .bind(Sha256::digest(code.as_bytes()).to_vec())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(scope, "propose");
    assert_eq!(uri, "http://localhost:5678/callback");
    assert_eq!(challenge, CHALLENGE);
    assert!((500.0..=600.0).contains(&secs), "{secs}");
    let plain: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM oauth_codes WHERE position($1::bytea in code_hash) > 0",
    )
    .bind(code.as_bytes().to_vec())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(plain, 0);

    // 没有 state 就不带。
    let r = consent(
        &env,
        &cookie,
        params(&client, REDIRECT, None),
        "read",
        "deny",
    )
    .await;
    assert!(url_param(r.body["redirect"].as_str().unwrap(), "state").is_none());
    // 非法 scope / decision。
    let r = consent(
        &env,
        &cookie,
        params(&client, REDIRECT, None),
        "admin",
        "allow",
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = consent(
        &env,
        &cookie,
        params(&client, REDIRECT, None),
        "read",
        "maybe",
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn consent_rejects_form_posts() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let body = format!(
        "scope=read&decision=allow&client_id={client}&redirect_uri={}",
        pct(REDIRECT)
    );
    let req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v1/oauth/authorize")
        .header(axum::http::header::COOKIE, cookie)
        .header(
            axum::http::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(axum::body::Body::from(body))
        .unwrap();
    let res = env.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth_codes")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn consent_caps_connections_at_ten() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let player = me(&env, &cookie).await["player"]["id"].as_i64().unwrap();
    let world: i64 = sqlx::query_scalar("SELECT id FROM worlds LIMIT 1")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let mut clients = Vec::new();
    for i in 0..10u8 {
        let redirect = format!("https://c{i}.example/cb");
        let id = register_client(&env, &redirect).await;
        let pk: i64 = sqlx::query_scalar("SELECT id FROM oauth_clients WHERE client_id = $1")
            .bind(&id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, created_at, expires_at,
                                       kind, oauth_client_id, refresh_token_hash, connection_expires_at)
             VALUES ($1, $2, 'read', 'o', $3, now(), now() + interval '1 day',
                     'oauth', $4, $5, now() + interval '30 days')",
        )
        .bind(world)
        .bind(player)
        .bind(vec![i; 32])
        .bind(pk)
        .bind(vec![i + 100; 32])
        .execute(&env.pool)
        .await
        .unwrap();
        clients.push((id, redirect));
    }
    // 第 11 个客户端：409。
    let newcomer = register_client(&env, "https://new.example/cb").await;
    let r = consent(
        &env,
        &cookie,
        params(&newcomer, "https://new.example/cb", None),
        "read",
        "allow",
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.body);
    assert_eq!(r.body["code"], "OAUTH_TOO_MANY");
    // 同一客户端再授权不受限（换令牌时会替换旧连接）。
    let (id, redirect) = &clients[3];
    let r = consent(&env, &cookie, params(id, redirect, None), "read", "allow").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    // 撤销一条后新客户端可以授权。
    sqlx::query(
        "UPDATE agent_grants SET revoked_at = now()
         WHERE oauth_client_id = (SELECT id FROM oauth_clients WHERE client_id = $1)",
    )
    .bind(&clients[0].0)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = consent(
        &env,
        &cookie,
        params(&newcomer, "https://new.example/cb", None),
        "read",
        "allow",
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn authorize_page_forbids_framing() {
    let env = setup().await;
    let dir = std::env::temp_dir().join(format!("town-oauth-web-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "PLAYER INDEX").unwrap();
    let state = town_server::prepare(env.pool.clone(), 20261218)
        .await
        .unwrap();
    let app = town_server::app(state, Some(dir.clone()));
    let get = |uri: &str| {
        let req = axum::http::Request::get(uri.to_owned())
            .body(axum::body::Body::empty())
            .unwrap();
        app.clone().oneshot(req)
    };
    let res = get("/oauth/authorize?x=1").await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let h = res.headers();
    assert_eq!(h["x-frame-options"], "DENY");
    assert_eq!(h["content-security-policy"], "frame-ancestors 'none'");
    assert_eq!(h["referrer-policy"], "no-referrer");
    // 其他页面不加。
    let res = get("/island/1").await.unwrap();
    assert!(res.headers().get("x-frame-options").is_none());
    std::fs::remove_dir_all(dir).unwrap();
    cleanup(env).await;
}
