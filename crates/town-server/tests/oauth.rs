//! 远程 MCP 的 OAuth：元数据、动态注册、凭据类型约束。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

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
