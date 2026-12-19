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
    assert_eq!(r.headers["cache-control"], "no-store");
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
    assert_eq!(r.headers["cache-control"], "no-store");
    let to = r.body["redirect"].as_str().unwrap();
    assert!(to.starts_with("http://localhost:5678/callback?"), "{to}");
    assert_eq!(url_param(to, "error").unwrap(), "access_denied");
    assert_eq!(url_param(to, "state").unwrap(), "a b&c=d");
    assert_eq!(url_param(to, "iss").unwrap(), "https://town.example.com");
    assert!(!authorized().await, "拒绝不算授权过");

    let r = consent(&env, &cookie, p, "propose", "allow").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.headers["cache-control"], "no-store");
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
    // 带了空的 state 也原样带回。
    let r = consent(
        &env,
        &cookie,
        params(&client, REDIRECT, Some("")),
        "read",
        "deny",
    )
    .await;
    assert_eq!(
        url_param(r.body["redirect"].as_str().unwrap(), "state").as_deref(),
        Some("")
    );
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
async fn consent_prunes_codes_expired_over_a_day() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let (stale, _) = authorize_code(&env, &cookie, &client, "read").await;
    let (recent, _) = authorize_code(&env, &cookie, &client, "read").await;
    let set_expiry = |code: String, ago: &'static str| {
        let pool = env.pool.clone();
        async move {
            sqlx::query(
                "UPDATE oauth_codes SET expires_at = now() - $2::interval WHERE code_hash = $1",
            )
            .bind(Sha256::digest(code.as_bytes()).to_vec())
            .bind(ago)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    set_expiry(stale.clone(), "25 hours").await;
    set_expiry(recent.clone(), "1 hour").await;
    let exists = |code: String| {
        let pool = env.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM oauth_codes WHERE code_hash = $1)",
            )
            .bind(Sha256::digest(code.as_bytes()).to_vec())
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    // 下一次同意时清掉过期超过一天的码，刚过期的留着。
    let (fresh, _) = authorize_code(&env, &cookie, &client, "read").await;
    assert!(!exists(stale).await, "过期超过一天的码应被清掉");
    assert!(exists(recent).await, "过期不到一天的码保留");
    assert!(exists(fresh).await);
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
    let res = get("/oauth/authorize/").await.unwrap();
    assert_eq!(res.headers()["x-frame-options"], "DENY");
    // 其他页面不加。
    let res = get("/island/1").await.unwrap();
    assert!(res.headers().get("x-frame-options").is_none());
    std::fs::remove_dir_all(dir).unwrap();
    cleanup(env).await;
}

// ---------- 令牌端点、刷新轮换、撤销 ----------

/// 用访问令牌调 GET /api/v1/me，返回状态码。
async fn me_status(env: &Env, access: &str) -> StatusCode {
    call_auth(
        &env.app,
        Method::GET,
        "/api/v1/me",
        &format!("Bearer {access}"),
        None,
        None,
    )
    .await
    .status
}

fn assert_grant_error(r: &Reply, error: &str) {
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    assert_eq!(r.body["error"], error, "{}", r.body);
    assert!(r.body["error_description"].is_string(), "{}", r.body);
    assert_eq!(r.headers["cache-control"], "no-store");
}

async fn grant_items(env: &Env, cookie: &str) -> Vec<serde_json::Value> {
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/agent-grants",
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["items"].as_array().unwrap().clone()
}

async fn grant_id_of(env: &Env, access: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM agent_grants WHERE token_hash = $1")
        .bind(Sha256::digest(access.as_bytes()).to_vec())
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn oauth_grant_count(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM agent_grants WHERE kind = 'oauth'")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn code_exchange_yields_working_token() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let (code, verifier) = authorize_code(&env, &cookie, &client, "propose").await;
    let r = exchange(&env, &code, &client, &verifier).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.headers["cache-control"], "no-store");
    let access = tok(&r.body, "access_token");
    let refresh_token = tok(&r.body, "refresh_token");
    assert!(access.starts_with("tt_") && access.len() == 67, "{access}");
    assert!(
        refresh_token.starts_with("ttr_") && refresh_token.len() == 68,
        "{refresh_token}"
    );
    assert_eq!(r.body["token_type"], "Bearer");
    assert_eq!(r.body["expires_in"], 86400);
    assert_eq!(r.body["scope"], "propose offline_access");
    assert_eq!(me_status(&env, &access).await, StatusCode::OK);
    // 刷新令牌放进 Authorization 头不被接受。
    assert_eq!(
        me_status(&env, &refresh_token).await,
        StatusCode::UNAUTHORIZED
    );

    // 库里：oauth 行、30 天连接、只存摘要。
    let (kind, label, scope, conn_days, refresh_ok): (String, String, String, f64, bool) =
        sqlx::query_as(
            "SELECT kind, label, scope,
                    extract(epoch FROM connection_expires_at - created_at)::float8 / 86400,
                    refresh_token_hash = $2
             FROM agent_grants WHERE token_hash = $1",
        )
        .bind(Sha256::digest(access.as_bytes()).to_vec())
        .bind(Sha256::digest(refresh_token.as_bytes()).to_vec())
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(kind, "oauth");
    assert_eq!(label, "测试客户端");
    assert_eq!(scope, "propose");
    assert!((conn_days - 30.0).abs() < 1e-6, "{conn_days}");
    assert!(refresh_ok);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn code_exchange_rejects_bad_inputs() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let other = register_client(&env, REDIRECT).await;

    // 错的 verifier。
    let (code, _) = authorize_code(&env, &cookie, &client, "read").await;
    let r = exchange(&env, &code, &client, &"x".repeat(43)).await;
    assert_grant_error(&r, "invalid_grant");
    // 回调地址与授权时不同（回环换端口也不行：换码时逐字比较）。
    let (code, verifier) = authorize_code(&env, &cookie, &client, "read").await;
    let r = exchange_with(
        &env,
        &[
            ("code", &code),
            ("redirect_uri", "http://localhost:5678/callback"),
            ("client_id", &client),
            ("code_verifier", &verifier),
        ],
    )
    .await;
    assert_grant_error(&r, "invalid_grant");
    // 换了 client_id。
    let (code, verifier) = authorize_code(&env, &cookie, &client, "read").await;
    let r = exchange(&env, &code, &other, &verifier).await;
    assert_grant_error(&r, "invalid_grant");
    // resource 与授权时不同。
    let (code, verifier) = authorize_with(
        &env,
        &cookie,
        &client,
        "read",
        json!({"resource": "http://127.0.0.1:8080/mcp"}),
    )
    .await;
    let r = exchange_with(
        &env,
        &[
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("client_id", &client),
            ("code_verifier", &verifier),
            ("resource", "http://127.0.0.1:8080"),
        ],
    )
    .await;
    assert_grant_error(&r, "invalid_grant");
    // 过期的码。
    let (code, verifier) = authorize_code(&env, &cookie, &client, "read").await;
    sqlx::query("UPDATE oauth_codes SET expires_at = now() - interval '1 second'")
        .execute(&env.pool)
        .await
        .unwrap();
    let r = exchange(&env, &code, &client, &verifier).await;
    assert_grant_error(&r, "invalid_grant");
    // 乱写的码。
    let r = exchange(&env, &format!("ttc_{}", "0".repeat(64)), &client, VERIFIER).await;
    assert_grant_error(&r, "invalid_grant");
    assert_eq!(oauth_grant_count(&env).await, 0);

    // 参数层面的错误。
    let r = exchange(&env, "ttc_x", "nope", VERIFIER).await;
    assert_grant_error(&r, "invalid_client");
    let r = exchange_with(&env, &[("client_id", &client)]).await;
    assert_grant_error(&r, "invalid_request");
    let r = form(&env, "/oauth/token", &[("grant_type", "password")]).await;
    assert_grant_error(&r, "unsupported_grant_type");
    let r = form(&env, "/oauth/token", &[("client_id", &client)]).await;
    assert_grant_error(&r, "invalid_request");

    // resource 相同则可以换。
    let (code, verifier) = authorize_with(
        &env,
        &cookie,
        &client,
        "read",
        json!({"resource": "http://127.0.0.1:8080/mcp"}),
    )
    .await;
    let r = exchange_with(
        &env,
        &[
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("client_id", &client),
            ("code_verifier", &verifier),
            ("resource", "http://127.0.0.1:8080/mcp"),
        ],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["scope"], "read offline_access");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn reused_code_revokes_connection() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let (code, verifier) = authorize_code(&env, &cookie, &client, "propose").await;
    let first = exchange(&env, &code, &client, &verifier).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let access = tok(&first.body, "access_token");
    assert_eq!(me_status(&env, &access).await, StatusCode::OK);
    let again = exchange(&env, &code, &client, &verifier).await;
    assert_grant_error(&again, "invalid_grant");
    assert_eq!(me_status(&env, &access).await, StatusCode::UNAUTHORIZED);
    let r = refresh(&env, &tok(&first.body, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn refresh_rotates_tokens() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "propose").await;
    let old_access = tok(&t1, "access_token");
    let id = grant_id_of(&env, &old_access).await;
    let r = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.headers["cache-control"], "no-store");
    assert_eq!(r.body["token_type"], "Bearer");
    assert_eq!(r.body["expires_in"], 86400);
    assert_eq!(r.body["scope"], "propose offline_access");
    let new_access = tok(&r.body, "access_token");
    let new_refresh = tok(&r.body, "refresh_token");
    assert!(new_refresh.starts_with("ttr_"));
    assert_ne!(new_refresh, tok(&t1, "refresh_token"));
    assert_eq!(me_status(&env, &old_access).await, StatusCode::UNAUTHORIZED);
    assert_eq!(me_status(&env, &new_access).await, StatusCode::OK);
    assert_eq!(grant_id_of(&env, &new_access).await, id);
    let items = grant_items(&env, &cookie).await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["id"], id);
    // 新的刷新令牌继续可用。
    let r = refresh(&env, &new_refresh, &client).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn refresh_within_grace_rotates_again() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "propose").await;
    let r1 = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_eq!(r1.status, StatusCode::OK, "{}", r1.body);
    // 客户端没收到 r1，立刻用旧刷新令牌重试。
    let r2 = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_eq!(r2.status, StatusCode::OK, "{}", r2.body);
    assert_eq!(
        me_status(&env, &tok(&r1.body, "access_token")).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        me_status(&env, &tok(&r2.body, "access_token")).await,
        StatusCode::OK
    );
    // r2 的刷新令牌可用。r1 的已作废：再出示会被当作重放撤销整条连接，
    // 见 retired_refresh_token_revokes_connection。
    let r = refresh(&env, &tok(&r2.body, "refresh_token"), &client).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn grace_window_is_anchored_to_first_rotation() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "propose").await;
    let old = tok(&t1, "refresh_token");
    let id = grant_id_of(&env, &tok(&t1, "access_token")).await;
    let rotated_at = || async {
        sqlx::query_scalar::<_, f64>(
            "SELECT extract(epoch FROM refresh_rotated_at)::float8 FROM agent_grants WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
    };
    let r1 = refresh(&env, &old, &client).await;
    assert_eq!(r1.status, StatusCode::OK, "{}", r1.body);
    let first = rotated_at().await;
    // 宽限内重复出示旧令牌两次：都成功，且不挪动窗口起点。
    for _ in 0..2 {
        let r = refresh(&env, &old, &client).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        assert_eq!(
            rotated_at().await,
            first,
            "宽限内再轮换不得更新 refresh_rotated_at"
        );
    }
    sqlx::query(
        "UPDATE agent_grants SET refresh_rotated_at = now() - interval '61 seconds' WHERE id = $1",
    )
    .bind(id)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = refresh(&env, &old, &client).await;
    assert_grant_error(&r, "invalid_grant");
    let revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM agent_grants WHERE id = $1")
            .bind(id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(revoked, "窗口过后旧令牌视为重放，撤销整条连接");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn retired_refresh_token_revokes_connection() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t0 = connect(&env, &cookie, &client, "propose").await;
    let r0 = tok(&t0, "refresh_token");
    let id = grant_id_of(&env, &tok(&t0, "access_token")).await;
    // 正常客户端：R0 → R1。
    let t1 = refresh(&env, &r0, &client).await;
    assert_eq!(t1.status, StatusCode::OK, "{}", t1.body);
    // 偷到 R0 的人在宽限内抢先：R0 → R2。
    let t2 = refresh(&env, &r0, &client).await;
    assert_eq!(t2.status, StatusCode::OK, "{}", t2.body);
    let a2 = tok(&t2.body, "access_token");
    assert_eq!(me_status(&env, &a2).await, StatusCode::OK);
    // 正常客户端要等访问令牌快过期才再刷新，远晚于 R1 作废后的 60 秒；60 秒内出示会被当作
    // 并发刷新只拒绝不撤销（见 parallel_refresh_does_not_revoke_connection），所以把作废时间拨回。
    age_retired(&env, &tok(&t1.body, "refresh_token")).await;
    // 正常客户端拿 R1 来刷新：R1 已被作废 → 重放，整条连接撤销，R2 那组也失效。
    let r = refresh(&env, &tok(&t1.body, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    let revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM agent_grants WHERE id = $1")
            .bind(id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(revoked, "作废的刷新令牌再出现应撤销整条连接");
    assert_eq!(me_status(&env, &a2).await, StatusCode::UNAUTHORIZED);
    let r = refresh(&env, &tok(&t2.body, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    cleanup(env).await;
}

/// 把某个已作废刷新令牌的作废时间拨回 61 秒。
async fn age_retired(env: &Env, refresh_token: &str) {
    let n = sqlx::query(
        "UPDATE oauth_retired_refresh SET retired_at = now() - interval '61 seconds'
         WHERE token_hash = $1",
    )
    .bind(Sha256::digest(refresh_token.as_bytes()).to_vec())
    .execute(&env.pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(n, 1, "令牌应在作废表里");
}

async fn is_revoked(env: &Env, id: i64) -> bool {
    sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM agent_grants WHERE id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn parallel_refresh_does_not_revoke_connection() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t0 = connect(&env, &cookie, &client, "propose").await;
    let r1 = tok(&t0, "refresh_token");
    let id = grant_id_of(&env, &tok(&t0, "access_token")).await;
    // 同一客户端的两个请求同时拿 R1 刷新：A 得到 R2，B 在宽限内得到 R3（R2 随之作废）。
    let a = refresh(&env, &r1, &client).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.body);
    let b = refresh(&env, &r1, &client).await;
    assert_eq!(b.status, StatusCode::OK, "{}", b.body);
    let r2 = tok(&a.body, "refresh_token");
    // A 随即出示 R2：只拒绝，连接保留，R3 那组照常可用。
    let r = refresh(&env, &r2, &client).await;
    assert_grant_error(&r, "invalid_grant");
    assert!(!is_revoked(&env, id).await, "并发刷新不应撤销连接");
    assert_eq!(
        me_status(&env, &tok(&b.body, "access_token")).await,
        StatusCode::OK
    );
    let r = refresh(&env, &tok(&b.body, "refresh_token"), &client).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    // R2 作废已超过 60 秒再出现：按重放撤销整条连接。
    age_retired(&env, &r2).await;
    let r = refresh(&env, &r2, &client).await;
    assert_grant_error(&r, "invalid_grant");
    assert!(is_revoked(&env, id).await, "超过 60 秒的作废令牌应撤销连接");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn normally_retired_refresh_token_revokes_immediately() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t0 = connect(&env, &cookie, &client, "propose").await;
    let id = grant_id_of(&env, &tok(&t0, "access_token")).await;
    // R0 → R1 → R2 都是正常轮换；R0 不是 prev，也不是宽限内再轮换作废的。
    let t1 = refresh(&env, &tok(&t0, "refresh_token"), &client).await;
    assert_eq!(t1.status, StatusCode::OK, "{}", t1.body);
    let t2 = refresh(&env, &tok(&t1.body, "refresh_token"), &client).await;
    assert_eq!(t2.status, StatusCode::OK, "{}", t2.body);
    let r = refresh(&env, &tok(&t0, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    assert!(
        is_revoked(&env, id).await,
        "正常轮换作废的令牌立即出现也应撤销"
    );
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn revoke_endpoint_accepts_retired_refresh_token() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t0 = connect(&env, &cookie, &client, "read").await;
    let t1 = refresh(&env, &tok(&t0, "refresh_token"), &client).await;
    assert_eq!(t1.status, StatusCode::OK, "{}", t1.body);
    let t2 = refresh(&env, &tok(&t1.body, "refresh_token"), &client).await;
    assert_eq!(t2.status, StatusCode::OK, "{}", t2.body);
    // R0 既不是当前也不是 prev，只在作废表里。
    let r = form(
        &env,
        "/oauth/revoke",
        &[("token", &tok(&t0, "refresh_token"))],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        me_status(&env, &tok(&t2.body, "access_token")).await,
        StatusCode::UNAUTHORIZED
    );
    let r = refresh(&env, &tok(&t2.body, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn refresh_replay_after_grace_revokes() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    assert_eq!(settle(&env, &cookie, "settle").await.status, StatusCode::OK);
    let island = me(&env, &cookie).await["member"]["islandId"].clone();
    let client = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "propose").await;
    let r1 = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_eq!(r1.status, StatusCode::OK, "{}", r1.body);
    let access = tok(&r1.body, "access_token");
    let id = grant_id_of(&env, &access).await;
    let p = call_auth(
        &env.app,
        Method::POST,
        "/api/v1/proposals",
        &format!("Bearer {access}"),
        None,
        Some(
            json!({"kind": "apply", "islandId": island, "expectedVersion": 1,
                    "maxSpend": 100, "actions": sample_actions()}),
        ),
    )
    .await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.body);
    assert_eq!(p.body["status"], "pending");

    sqlx::query(
        "UPDATE agent_grants SET refresh_rotated_at = now() - interval '61 seconds' WHERE id = $1",
    )
    .bind(id)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    let revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM agent_grants WHERE id = $1")
            .bind(id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(revoked, "重放应撤销整条连接");
    let status: String = sqlx::query_scalar("SELECT status FROM proposals WHERE id = $1")
        .bind(p.body["id"].as_i64().unwrap())
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(status, "revoked");
    assert_eq!(me_status(&env, &access).await, StatusCode::UNAUTHORIZED);
    let r = refresh(&env, &tok(&r1.body, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn proposal_confirmable_after_access_token_expires() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    assert_eq!(settle(&env, &cookie, "settle").await.status, StatusCode::OK);
    let island = me(&env, &cookie).await["member"]["islandId"].clone();
    let client = register_client(&env, REDIRECT).await;
    let t = connect(&env, &cookie, &client, "propose").await;
    let access = tok(&t, "access_token");
    let id = grant_id_of(&env, &access).await;
    let p = call_auth(
        &env.app,
        Method::POST,
        "/api/v1/proposals",
        &format!("Bearer {access}"),
        None,
        Some(
            json!({"kind": "apply", "islandId": island, "expectedVersion": 1,
                    "maxSpend": 100, "actions": sample_actions()}),
        ),
    )
    .await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.body);
    // 访问令牌过期，但 30 天的连接还在：提案仍可确认。
    sqlx::query("UPDATE agent_grants SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(me_status(&env, &access).await, StatusCode::UNAUTHORIZED);
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/proposals/{}/confirm", p.body["id"]),
        Some(&cookie),
        None,
        Some(json!({"digest": p.body["digest"]})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let status: String = sqlx::query_scalar("SELECT status FROM proposals WHERE id = $1")
        .bind(p.body["id"].as_i64().unwrap())
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(status, "confirmed");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn refresh_rejected_after_connection_expiry() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "read").await;
    sqlx::query(
        "UPDATE agent_grants SET expires_at = now() - interval '2 seconds',
                                 connection_expires_at = now() - interval '1 second'",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let r = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn refresh_rejected_after_player_revokes() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "read").await;
    let id = grant_id_of(&env, &tok(&t1, "access_token")).await;
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/agent-grants/{id}/revoke"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(r.body["revokedAt"].is_string());
    assert_eq!(r.body["kind"], "oauth");
    let r = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn refresh_rejected_for_other_client() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let other = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "read").await;
    let r = refresh(&env, &tok(&t1, "refresh_token"), &other).await;
    assert_grant_error(&r, "invalid_grant");
    let r = refresh(&env, &tok(&t1, "refresh_token"), "nope").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // 不影响本来的客户端。
    let r = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    // 缺参数 / 乱写的刷新令牌。
    let r = form(
        &env,
        "/oauth/token",
        &[("grant_type", "refresh_token"), ("client_id", &client)],
    )
    .await;
    assert_grant_error(&r, "invalid_request");
    let r = refresh(&env, "ttr_nope", &client).await;
    assert_grant_error(&r, "invalid_grant");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn access_token_never_outlives_connection() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t1 = connect(&env, &cookie, &client, "read").await;
    sqlx::query(
        "UPDATE agent_grants SET expires_at = now() + interval '30 minutes',
                                 connection_expires_at = now() + interval '1 hour'",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let r = refresh(&env, &tok(&t1, "refresh_token"), &client).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let secs = r.body["expires_in"].as_i64().unwrap();
    assert!((3500..=3600).contains(&secs), "{secs}");
    let same: bool =
        sqlx::query_scalar("SELECT expires_at = connection_expires_at FROM agent_grants")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(same);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn reauthorize_same_client_replaces_old() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let first = connect(&env, &cookie, &client, "read").await;
    let first_id = grant_id_of(&env, &tok(&first, "access_token")).await;
    let second = connect(&env, &cookie, &client, "propose").await;
    assert_eq!(
        me_status(&env, &tok(&first, "access_token")).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        me_status(&env, &tok(&second, "access_token")).await,
        StatusCode::OK
    );
    let r = refresh(&env, &tok(&first, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");
    let items = grant_items(&env, &cookie).await;
    let live: Vec<_> = items
        .iter()
        .filter(|g| g["kind"] == "oauth" && g["revokedAt"].is_null())
        .collect();
    assert_eq!(live.len(), 1, "{items:?}");
    assert_eq!(live[0]["scope"], "propose");
    let old = items.iter().find(|g| g["id"] == first_id).unwrap();
    assert!(old["revokedAt"].is_string(), "{old}");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn code_exchange_rechecks_connection_cap() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let player = me(&env, &cookie).await["player"]["id"].as_i64().unwrap();
    let client = register_client(&env, REDIRECT).await;
    // 先拿到授权码，之后别的客户端占满 10 条。
    let (code, verifier) = authorize_code(&env, &cookie, &client, "read").await;
    let world: i64 = sqlx::query_scalar("SELECT id FROM worlds LIMIT 1")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    for i in 0..10u8 {
        let other = register_client(&env, &format!("https://c{i}.example/cb")).await;
        sqlx::query(
            "INSERT INTO agent_grants (world_id, player_id, scope, label, token_hash, expires_at,
                                       kind, oauth_client_id, refresh_token_hash, connection_expires_at)
             VALUES ($1, $2, 'read', 'o', $3, now() + interval '1 day', 'oauth',
                     (SELECT id FROM oauth_clients WHERE client_id = $4), $5, now() + interval '30 days')",
        )
        .bind(world)
        .bind(player)
        .bind(vec![i; 32])
        .bind(&other)
        .bind(vec![i + 100; 32])
        .execute(&env.pool)
        .await
        .unwrap();
    }
    let r = exchange(&env, &code, &client, &verifier).await;
    assert_grant_error(&r, "invalid_grant");
    assert!(
        r.body["error_description"]
            .as_str()
            .unwrap()
            .contains("撤销"),
        "{}",
        r.body
    );
    assert_eq!(oauth_grant_count(&env).await, 10);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn revoke_endpoint_kills_connection() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;

    // 用刷新令牌撤销。
    let t = connect(&env, &cookie, &client, "read").await;
    let r = form(
        &env,
        "/oauth/revoke",
        &[
            ("token", &tok(&t, "refresh_token")),
            ("token_type_hint", "refresh_token"),
        ],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.headers["cache-control"], "no-store");
    assert_eq!(
        me_status(&env, &tok(&t, "access_token")).await,
        StatusCode::UNAUTHORIZED
    );
    let r = refresh(&env, &tok(&t, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");

    // 用访问令牌撤销（提示写错也照样认）。
    let t = connect(&env, &cookie, &client, "read").await;
    let r = form(
        &env,
        "/oauth/revoke",
        &[
            ("token", &tok(&t, "access_token")),
            ("token_type_hint", "refresh_token"),
        ],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        me_status(&env, &tok(&t, "access_token")).await,
        StatusCode::UNAUTHORIZED
    );
    let r = refresh(&env, &tok(&t, "refresh_token"), &client).await;
    assert_grant_error(&r, "invalid_grant");

    // 未知令牌也 200；缺 token 参数 400。
    for junk in ["garbage", "ttr_00", &format!("tt_{}", "a".repeat(64))] {
        let r = form(&env, "/oauth/revoke", &[("token", junk)]).await;
        assert_eq!(r.status, StatusCode::OK, "{junk}: {}", r.body);
    }
    let r = form(&env, "/oauth/revoke", &[]).await;
    assert_grant_error(&r, "invalid_request");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn grants_list_shows_oauth_connection() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let long_name = "很长的客户端名字".repeat(6);
    let reg = register(
        &env,
        json!({"redirect_uris": [REDIRECT], "client_name": long_name}),
    )
    .await;
    let client = reg.body["client_id"].as_str().unwrap().to_owned();
    connect(&env, &cookie, &client, "propose").await;
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/agent-grants",
        Some(&cookie),
        None,
        Some(json!({"scope": "read", "label": "手动"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["kind"], "manual");
    assert!(r.body["connectionExpiresAt"].is_null());

    // 访问令牌过期但连接仍有效：仍算有效连接。
    sqlx::query(
        "UPDATE agent_grants SET expires_at = now() - interval '1 second' WHERE kind = 'oauth'",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let items = grant_items(&env, &cookie).await;
    assert_eq!(items.len(), 2, "{items:?}");
    let manual = items.iter().find(|g| g["kind"] == "manual").unwrap();
    assert!(manual["connectionExpiresAt"].is_null());
    let oauth = items.iter().find(|g| g["kind"] == "oauth").unwrap();
    assert_eq!(oauth["scope"], "propose");
    assert_eq!(
        oauth["label"],
        long_name.chars().take(32).collect::<String>()
    );
    let exp = oauth["connectionExpiresAt"].as_str().unwrap();
    assert!(exp.ends_with('Z') && exp.len() == 20, "{exp}");
    assert!(oauth["revokedAt"].is_null());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn read_scope_token_cannot_propose() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let client = register_client(&env, REDIRECT).await;
    let t = connect(&env, &cookie, &client, "read").await;
    assert_eq!(t["scope"], "read offline_access");
    let access = tok(&t, "access_token");
    assert_eq!(me_status(&env, &access).await, StatusCode::OK);
    let r = call_auth(
        &env.app,
        Method::POST,
        "/api/v1/proposals",
        &format!("Bearer {access}"),
        None,
        Some(json!({"kind": "note", "islandId": 1, "aboutSeq": 1, "text": "x"})),
    )
    .await;
    // 与现有 read 凭据相同（tests/m4.rs t06_proposals）：403 AGENT_SCOPE。
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["code"], "AGENT_SCOPE");
    cleanup(env).await;
}
