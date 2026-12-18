//! M4 验收（服务端部分）：T06 AI 凭据与 Bearer 鉴权。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};

const GRANTS: &str = "/api/v1/agent-grants";

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

async fn create_grant(env: &Env, cookie: &str, body: Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        GRANTS,
        Some(cookie),
        None,
        Some(body),
    )
    .await
}

async fn new_token(env: &Env, cookie: &str, label: &str) -> (Value, String) {
    let r = create_grant(env, cookie, json!({"scope": "read", "label": label})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let token = r.body["token"].as_str().unwrap().to_owned();
    (r.body["id"].clone(), token)
}

fn assert_err(r: &Reply, status: StatusCode, code: &str) {
    assert_eq!(r.status, status, "{}", r.body);
    assert_eq!(r.body["code"], code, "{}", r.body);
}

/// 会改变游戏状态的各张表的行数与各岛版本。
async fn snapshot(env: &Env) -> Value {
    let mut out = serde_json::Map::new();
    for table in [
        "events",
        "ledger",
        "content",
        "purchases",
        "commands",
        "memberships",
        "islands",
        "island_reads",
        "agent_grants",
    ] {
        let n: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&env.pool)
                .await
                .unwrap();
        out.insert(table.to_owned(), json!(n));
    }
    let versions: Vec<(i64, i64)> = sqlx::query_as("SELECT id, version FROM islands ORDER BY id")
        .fetch_all(&env.pool)
        .await
        .unwrap();
    out.insert("versions".to_owned(), json!(versions));
    let balances: Vec<(i64, i32)> =
        sqlx::query_as("SELECT player_id, balance FROM memberships ORDER BY player_id")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    out.insert("balances".to_owned(), json!(balances));
    Value::Object(out)
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t06_grants() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    let b = join(&env, "小白").await;
    assert_eq!(settle(&env, &a, "a-settle").await.status, StatusCode::OK);
    assert_eq!(settle(&env, &b, "b-settle").await.status, StatusCode::OK);
    let a_island = me(&env, &a).await["member"]["islandId"].clone();
    let b_island = me(&env, &b).await["member"]["islandId"].clone();
    let r = apply(&env, &a, "a-build", &a_island, 1, sample_actions()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let listing_id = island(&env, &a, &a_island).await["shop"]["listingId"].clone();

    // 创建：只此一次返回明文令牌，格式 tt_ + 64 位十六进制，默认 24 小时。
    let r = create_grant(&env, &a, json!({"scope": "read", "label": "我的 Claude"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["scope"], "read");
    assert_eq!(r.body["label"], "我的 Claude");
    assert!(r.body["expiresAt"].is_string(), "{}", r.body);
    let grant_id = r.body["id"].clone();
    let token = r.body["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("tt_"), "{token}");
    assert_eq!(token.len(), 3 + 64);
    assert!(token[3..].chars().all(|c| c.is_ascii_hexdigit()));
    let ttl_ok: bool = sqlx::query_scalar(
        "SELECT expires_at - created_at = interval '24 hours' FROM agent_grants WHERE id = $1",
    )
    .bind(grant_id.as_i64().unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(ttl_ok);
    let auth = bearer(&token);

    // 校验：范围、标签、有效期；未登录不能创建。
    let r = create_grant(
        &env,
        &a,
        json!({"scope": "propose", "label": "七天", "ttlHours": 168}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["scope"], "propose");
    for bad in [
        json!({"scope": "read", "label": "x", "ttlHours": 0}),
        json!({"scope": "read", "label": "x", "ttlHours": 169}),
        json!({"scope": "read", "label": "  "}),
        json!({"scope": "admin", "label": "x"}),
    ] {
        let r = create_grant(&env, &a, bad.clone()).await;
        assert!(
            r.status.is_client_error(),
            "{bad} → {} {}",
            r.status,
            r.body
        );
    }
    let r = call(
        &env.app,
        Method::POST,
        GRANTS,
        None,
        None,
        Some(json!({"scope": "read", "label": "x"})),
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "UNAUTHORIZED");

    // AI 可读接口：身份是凭据的主人。
    let r = call_auth(&env.app, Method::GET, "/api/v1/me", &auth, None, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["player"]["nickname"], "阿橘");
    assert_eq!(r.body["member"]["islandId"], a_island);
    for uri in [
        "/api/v1/islands".to_owned(),
        format!("/api/v1/islands/{a_island}"),
        format!("/api/v1/islands/{a_island}?atSeq=1"),
        format!("/api/v1/islands/{b_island}"),
        format!("/api/v1/islands/{a_island}/events"),
        format!("/api/v1/islands/{a_island}/guestbook"),
        "/api/v1/chronicle".to_owned(),
        "/api/v1/inventory".to_owned(),
    ] {
        let r = call_auth(&env.app, Method::GET, &uri, &auth, None, None).await;
        assert_eq!(r.status, StatusCode::OK, "{uri}: {}", r.body);
    }
    let r = call_auth(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{a_island}"),
        &auth,
        None,
        None,
    )
    .await;
    assert_eq!(r.body["isOwner"], true);
    let used: bool =
        sqlx::query_scalar("SELECT last_used_at IS NOT NULL FROM agent_grants WHERE id = $1")
            .bind(grant_id.as_i64().unwrap())
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(used, "成功使用后应记录 last_used_at");

    // 带 Bearer 时只按 Bearer 认证：同时带 B 的会话，身份仍是 A。
    let r = call_auth(&env.app, Method::GET, "/api/v1/me", &auth, Some(&b), None).await;
    assert_eq!(r.body["player"]["nickname"], "阿橘", "{}", r.body);

    // 写操作与非 AI 接口一律拒绝 Bearer，且什么都不变；即使同时带着有效会话也不回落。
    let before = snapshot(&env).await;
    let commands = [
        json!({"type": "settle"}),
        json!({"type": "apply", "islandId": a_island, "expectedVersion": 5,
               "actions": [{"type": "build", "kind": "tree", "x": 5, "y": 9}]}),
        json!({"type": "buy", "listingId": listing_id, "expectedListingVersion": 0, "expectedPrice": 5}),
        json!({"type": "leave_message", "islandId": b_island, "text": "你好"}),
    ];
    for body in &commands {
        for cookie in [None, Some(a.as_str())] {
            let r = call_auth(
                &env.app,
                Method::POST,
                "/api/v1/commands",
                &auth,
                cookie,
                Some(body.clone()),
            )
            .await;
            assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_NOT_ALLOWED");
        }
    }
    let forbidden = [
        (
            Method::POST,
            format!("/api/v1/islands/{a_island}/read"),
            Some(json!({"seq": 1})),
        ),
        (
            Method::POST,
            format!("/api/v1/islands/{a_island}/preview"),
            Some(json!({"actions": []})),
        ),
        (Method::GET, "/api/v1/stream".to_owned(), None),
        (Method::GET, "/api/v1/me/summary".to_owned(), None),
        (Method::GET, GRANTS.to_owned(), None),
        (
            Method::POST,
            GRANTS.to_owned(),
            Some(json!({"scope": "read", "label": "再来一个"})),
        ),
        (Method::POST, format!("{GRANTS}/{grant_id}/revoke"), None),
        (Method::POST, "/api/v1/logout".to_owned(), None),
        (
            Method::POST,
            "/api/v1/invites/redeem".to_owned(),
            Some(json!({"code": "x", "nickname": "y"})),
        ),
    ];
    for (method, uri, body) in &forbidden {
        for cookie in [None, Some(a.as_str())] {
            let r = call_auth(&env.app, method.clone(), uri, &auth, cookie, body.clone()).await;
            assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_NOT_ALLOWED");
        }
    }
    assert_eq!(snapshot(&env).await, before, "Bearer 不应改变任何状态");
    // 会话仍然有效（logout 被拒绝，没有注销 A）。
    me(&env, &a).await;

    // 无效令牌：空、乱写、非 Bearer 方案、过期、撤销 → AGENT_TOKEN_INVALID，即使带着有效会话。
    let zeros = format!("tt_{}", "0".repeat(64));
    for bad in [
        "Bearer".to_owned(),
        "Bearer ".to_owned(),
        "Bearer nonsense".to_owned(),
        bearer(&zeros),
        bearer(&token[3..]),
        format!("Basic {token}"),
        token.clone(),
    ] {
        for cookie in [None, Some(a.as_str())] {
            let r = call_auth(&env.app, Method::GET, "/api/v1/me", &bad, cookie, None).await;
            assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_TOKEN_INVALID");
        }
    }
    // 不带任何凭据仍是普通未登录。
    let r = call(&env.app, Method::GET, "/api/v1/me", None, None, None).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "UNAUTHORIZED");

    let (expired_id, expired) = new_token(&env, &a, "将过期").await;
    let r = call_auth(
        &env.app,
        Method::GET,
        "/api/v1/me",
        &bearer(&expired),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    sqlx::query("UPDATE agent_grants SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(expired_id.as_i64().unwrap())
        .execute(&env.pool)
        .await
        .unwrap();
    let r = call_auth(
        &env.app,
        Method::GET,
        "/api/v1/me",
        &bearer(&expired),
        None,
        None,
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_TOKEN_INVALID");

    // 撤销：B 不能撤销 A 的凭据（404）；A 撤销后立即失效。
    let (revoke_id, revoked) = new_token(&env, &a, "将撤销").await;
    let revoke_uri = format!("{GRANTS}/{revoke_id}/revoke");
    let r = call(&env.app, Method::POST, &revoke_uri, Some(&b), None, None).await;
    assert_err(&r, StatusCode::NOT_FOUND, "GRANT_NOT_FOUND");
    let r = call_auth(
        &env.app,
        Method::GET,
        "/api/v1/me",
        &bearer(&revoked),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "B 的撤销不应生效：{}", r.body);
    let r = call(&env.app, Method::POST, &revoke_uri, Some(&a), None, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(r.body["revokedAt"].is_string(), "{}", r.body);
    assert!(r.body.get("token").is_none());
    let r = call_auth(
        &env.app,
        Method::GET,
        "/api/v1/me",
        &bearer(&revoked),
        None,
        None,
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_TOKEN_INVALID");
    let r = call(
        &env.app,
        Method::POST,
        &format!("{GRANTS}/999999/revoke"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_err(&r, StatusCode::NOT_FOUND, "GRANT_NOT_FOUND");
    // 撤销不影响其他凭据。
    let r = call_auth(&env.app, Method::GET, "/api/v1/me", &auth, None, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    // 列表：只有本人的凭据，不含令牌。
    let r = call(&env.app, Method::GET, GRANTS, Some(&a), None, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let items = r.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 4, "{}", r.body);
    let listed = r.body.to_string();
    for t in [&token, &expired, &revoked] {
        assert!(!listed.contains(t.as_str()), "列表泄露了令牌");
        assert!(!listed.contains(&t[3..]));
    }
    for item in items {
        assert!(item.get("token").is_none(), "{item}");
        assert!(item.get("tokenHash").is_none(), "{item}");
        assert!(item["id"].is_i64() && item["scope"].is_string() && item["label"].is_string());
    }
    let revoked_item = items.iter().find(|i| i["id"] == revoke_id).unwrap();
    assert!(revoked_item["revokedAt"].is_string());
    let first = items.iter().find(|i| i["id"] == grant_id).unwrap();
    assert!(first["lastUsedAt"].is_string() && first["revokedAt"].is_null());
    let r = call(&env.app, Method::GET, GRANTS, Some(&b), None, None).await;
    assert_eq!(r.body["items"], json!([]), "{}", r.body);

    // 数据库里查不到令牌明文，只有 SHA-256 摘要。
    let rows: Vec<String> = sqlx::query_scalar("SELECT to_jsonb(g)::text FROM agent_grants g")
        .fetch_all(&env.pool)
        .await
        .unwrap();
    assert_eq!(rows.len(), 4);
    for row in &rows {
        for t in [&token, &expired, &revoked] {
            assert!(!row.contains(&t[3..]), "agent_grants 中出现令牌明文：{row}");
        }
    }
    let hashed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM agent_grants WHERE token_hash = sha256(convert_to($1, 'UTF8'))",
    )
    .bind(&token)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(hashed, 1);

    cleanup(env).await;
}
