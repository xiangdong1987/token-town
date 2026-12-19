//! M4 验收（服务端部分）：T06 AI 凭据与 Bearer 鉴权、提案与网页确认。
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

const PROPOSALS: &str = "/api/v1/proposals";

async fn propose_token(env: &Env, cookie: &str, label: &str) -> (Value, String) {
    let r = create_grant(env, cookie, json!({"scope": "propose", "label": label})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let token = r.body["token"].as_str().unwrap().to_owned();
    (r.body["id"].clone(), bearer(&token))
}

async fn propose(env: &Env, auth: &str, body: Value) -> Reply {
    call_auth(&env.app, Method::POST, PROPOSALS, auth, None, Some(body)).await
}

fn apply_proposal(island: &Value, version: i64, max_spend: i64, actions: Value) -> Value {
    json!({"kind": "apply", "islandId": island, "expectedVersion": version,
           "maxSpend": max_spend, "actions": actions})
}

/// 提交并断言成功，返回（编号, 摘要）。
async fn propose_ok(env: &Env, auth: &str, body: Value) -> (i64, String) {
    let r = propose(env, auth, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["status"], "pending", "{}", r.body);
    (
        r.body["id"].as_i64().unwrap(),
        r.body["digest"].as_str().unwrap().to_owned(),
    )
}

async fn confirm(env: &Env, cookie: &str, id: i64, digest: &str) -> Reply {
    call(
        &env.app,
        Method::POST,
        &format!("{PROPOSALS}/{id}/confirm"),
        Some(cookie),
        None,
        Some(json!({ "digest": digest })),
    )
    .await
}

async fn reject(env: &Env, cookie: &str, id: i64) -> Reply {
    call(
        &env.app,
        Method::POST,
        &format!("{PROPOSALS}/{id}/reject"),
        Some(cookie),
        None,
        None,
    )
    .await
}

async fn get_proposal(env: &Env, cookie: &str, id: i64) -> Reply {
    call(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}/{id}"),
        Some(cookie),
        None,
        None,
    )
    .await
}

async fn balance(env: &Env, cookie: &str) -> i64 {
    me(env, cookie).await["member"]["balance"].as_i64().unwrap()
}

/// 一座岛的历史（去掉入驻事件、时间与编号）：事件、建筑、商品、岛主账本。用来对比两座岛做了同样的事。
async fn history(env: &Env, island_id: &Value) -> Value {
    let id = island_id.as_i64().unwrap();
    let events: Vec<(i64, String, Value)> = sqlx::query_as(
        "SELECT seq, type, payload FROM events WHERE island_id = $1 AND type <> 'settled' ORDER BY seq",
    )
    .bind(id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    let buildings: Vec<(String, i16, i16, Option<String>)> =
        sqlx::query_as("SELECT kind, x, y, name FROM buildings WHERE island_id = $1 ORDER BY id")
            .bind(id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    let listings: Vec<(String, String, String, i32, i32, i64)> = sqlx::query_as(
        "SELECT l.name, l.description, l.icon, l.price, l.stock, l.version FROM listings l
         JOIN buildings b ON b.id = l.shop_id WHERE b.island_id = $1",
    )
    .bind(id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    let ledger: Vec<(i32, String, i32)> = sqlx::query_as(
        "SELECT l.delta, l.reason, l.balance_after FROM ledger l
         JOIN islands i ON i.owner_id = l.player_id WHERE i.id = $1 ORDER BY l.id",
    )
    .bind(id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    json!({ "events": events, "buildings": buildings, "listings": listings, "ledger": ledger })
}

async fn proposal_count(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM proposals")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t06_proposals() {
    use std::time::Duration;
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    let b = join(&env, "小白").await;
    let c = join(&env, "小黑").await;
    for (cookie, key) in [(&a, "a-settle"), (&b, "b-settle"), (&c, "c-settle")] {
        assert_eq!(settle(&env, cookie, key).await.status, StatusCode::OK);
    }
    let a_island = me(&env, &a).await["member"]["islandId"].clone();
    let c_island = me(&env, &c).await["member"]["islandId"].clone();
    let (_, a_read) = new_token(&env, &a, "只读").await;
    let a_read = bearer(&a_read);
    let (a_grant, a_auth) = propose_token(&env, &a, "提案").await;
    let (_, b_auth) = propose_token(&env, &b, "B 的提案").await;
    let sample = apply_proposal(&a_island, 1, 100, sample_actions());

    let mut a_stream = open_stream(&env, &a).await;
    let mut a_buf = String::new();
    let mut b_stream = open_stream(&env, &b).await;
    let mut b_buf = String::new();

    // 只有 propose 范围的 Bearer 能提交；read 凭据 403，浏览器会话 401，都不建提案。
    let r = propose(&env, &a_read, sample.clone()).await;
    assert_err(&r, StatusCode::FORBIDDEN, "AGENT_SCOPE");
    let r = call(
        &env.app,
        Method::POST,
        PROPOSALS,
        Some(&a),
        None,
        Some(sample.clone()),
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_REQUIRED");
    // 预演失败不建提案：版本不对、规则不过、超过 maxSpend。
    let r = propose(
        &env,
        &a_auth,
        apply_proposal(&a_island, 9, 100, sample_actions()),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "STATE_CHANGED");
    let r = propose(
        &env,
        &a_auth,
        apply_proposal(
            &a_island,
            1,
            100,
            json!([{"type":"build","kind":"home","x":32,"y":3}]),
        ),
    )
    .await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "OUT_OF_BOUNDS");
    let r = propose(
        &env,
        &a_auth,
        apply_proposal(&a_island, 1, 59, sample_actions()),
    )
    .await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "OVER_MAX_SPEND");
    assert_eq!(proposal_count(&env).await, 0);

    // 提交 M1 示例批次：pending，预览花费 60、余 40，余额不变、什么都没写。
    let before = snapshot(&env).await;
    let r = propose(&env, &a_auth, sample.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["status"], "pending");
    assert!(r.body["expiresAt"].is_string(), "{}", r.body);
    assert_eq!(r.body["preview"]["spent"], 60, "{}", r.body);
    assert_eq!(r.body["preview"]["balanceAfter"], 40, "{}", r.body);
    let costs: i64 = r.body["preview"]["costs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_i64().unwrap())
        .sum();
    assert_eq!(costs, 60);
    assert!(!r.body["preview"]["events"].as_array().unwrap().is_empty());
    let p1 = r.body["id"].as_i64().unwrap();
    let d1 = r.body["digest"].as_str().unwrap().to_owned();
    assert_eq!(d1.len(), 64, "SHA-256 十六进制：{d1}");
    assert_eq!(snapshot(&env).await, before, "提案不应改变游戏状态");
    assert_eq!(balance(&env, &a).await, 100);
    let ok_5min: bool = sqlx::query_scalar(
        "SELECT expires_at - created_at = interval '5 minutes' FROM proposals WHERE id = $1",
    )
    .bind(p1)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(ok_5min);

    // SSE：A 收到自己的提案事件，B 收不到。
    let (name, data) = next_event(&mut a_stream, &mut a_buf, Duration::from_secs(5))
        .await
        .expect("A 应收到提案事件");
    assert_eq!(name, "proposal");
    assert_eq!(data, json!({"proposalId": p1, "status": "pending"}));
    assert!(
        next_event(&mut b_stream, &mut b_buf, Duration::from_millis(300))
            .await
            .is_none(),
        "B 不应收到 A 的提案事件"
    );

    // 查看：本人会话与本人 Bearer 可以；B 一律 404。待确认列表只给会话。
    let r = get_proposal(&env, &a, p1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["status"], "pending");
    assert_eq!(r.body["digest"], d1.as_str());
    assert_eq!(r.body["kind"], "apply");
    let r = call_auth(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}/{p1}"),
        &a_auth,
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = get_proposal(&env, &b, p1).await;
    assert_err(&r, StatusCode::NOT_FOUND, "PROPOSAL_NOT_FOUND");
    let r = call_auth(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}/{p1}"),
        &b_auth,
        None,
        None,
    )
    .await;
    assert_err(&r, StatusCode::NOT_FOUND, "PROPOSAL_NOT_FOUND");
    let r = call(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}?status=pending"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let items = r.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", r.body);
    assert_eq!(items[0]["id"], p1);
    let r = call(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}?status=pending"),
        Some(&b),
        None,
        None,
    )
    .await;
    assert_eq!(r.body["items"], json!([]), "{}", r.body);
    let r = call_auth(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}?status=pending"),
        &a_auth,
        None,
        None,
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_NOT_ALLOWED");

    // 他人确认 → 404；本人用 Bearer 确认 / 拒绝 → 401 AGENT_NOT_ALLOWED（带着会话也不行）。
    let r = confirm(&env, &b, p1, &d1).await;
    assert_err(&r, StatusCode::NOT_FOUND, "PROPOSAL_NOT_FOUND");
    let r = reject(&env, &b, p1).await;
    assert_err(&r, StatusCode::NOT_FOUND, "PROPOSAL_NOT_FOUND");
    for cookie in [None, Some(a.as_str())] {
        for action in ["confirm", "reject"] {
            let r = call_auth(
                &env.app,
                Method::POST,
                &format!("{PROPOSALS}/{p1}/{action}"),
                &a_auth,
                cookie,
                Some(json!({ "digest": d1 })),
            )
            .await;
            assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_NOT_ALLOWED");
        }
    }
    assert_eq!(snapshot(&env).await, before);

    // 拒绝：rejected，余额不变；之后再确认 → PROPOSAL_NOT_PENDING。
    let r = reject(&env, &a, p1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["status"], "rejected");
    let (name, data) = next_event(&mut a_stream, &mut a_buf, Duration::from_secs(5))
        .await
        .expect("拒绝后 A 应收到提案事件");
    assert_eq!(name, "proposal");
    assert_eq!(data, json!({"proposalId": p1, "status": "rejected"}));
    assert!(
        next_event(&mut b_stream, &mut b_buf, Duration::from_millis(300))
            .await
            .is_none()
    );
    drop(a_stream);
    drop(b_stream);
    let r = confirm(&env, &a, p1, &d1).await;
    assert_err(&r, StatusCode::CONFLICT, "PROPOSAL_NOT_PENDING");
    let r = reject(&env, &a, p1).await;
    assert_err(&r, StatusCode::CONFLICT, "PROPOSAL_NOT_PENDING");
    assert_eq!(snapshot(&env).await, before, "拒绝不应有任何经济影响");
    assert_eq!(balance(&env, &a).await, 100);

    // 篡改：SQL 改 payload 后用原摘要确认 → DIGEST_MISMATCH，什么都不变；摘要写错也一样。
    let (p2, d2) = propose_ok(&env, &a_auth, sample.clone()).await;
    let r = confirm(&env, &a, p2, &"0".repeat(64)).await;
    assert_err(&r, StatusCode::CONFLICT, "DIGEST_MISMATCH");
    sqlx::query(
        "UPDATE proposals SET payload = jsonb_set(payload, '{maxSpend}', '1000') WHERE id = $1",
    )
    .bind(p2)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = confirm(&env, &a, p2, &d2).await;
    assert_err(&r, StatusCode::CONFLICT, "DIGEST_MISMATCH");
    assert_eq!(snapshot(&env).await, before);
    assert_eq!(reject(&env, &a, p2).await.status, StatusCode::OK);
    // 改动作：把房子挪个位置 → 同样 DIGEST_MISMATCH，不执行。
    let (p2b, d2b) = propose_ok(&env, &a_auth, sample.clone()).await;
    sqlx::query(
        "UPDATE proposals SET payload = jsonb_set(payload, '{actions,0,x}', '5') WHERE id = $1",
    )
    .bind(p2b)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = confirm(&env, &a, p2b, &d2b).await;
    assert_err(&r, StatusCode::CONFLICT, "DIGEST_MISMATCH");
    assert_eq!(snapshot(&env).await, before);
    assert_eq!(get_proposal(&env, &a, p2b).await.body["status"], "pending");
    assert_eq!(reject(&env, &a, p2b).await.status, StatusCode::OK);

    // 过期：SQL 把 expires_at 改到过去 → PROPOSAL_EXPIRED，状态变为 expired。
    let (p3, d3) = propose_ok(&env, &a_auth, sample.clone()).await;
    sqlx::query("UPDATE proposals SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(p3)
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(get_proposal(&env, &a, p3).await.body["status"], "expired");
    let r = confirm(&env, &a, p3, &d3).await;
    assert_err(&r, StatusCode::CONFLICT, "PROPOSAL_EXPIRED");
    assert_eq!(get_proposal(&env, &a, p3).await.body["status"], "expired");
    assert_eq!(snapshot(&env).await, before);

    // 正常确认（同时确认两次）：只执行一次，余 40，与 C 手动执行的岛史完全一致。
    let (p4, d4) = propose_ok(&env, &a_auth, sample.clone()).await;
    let (r1, r2) = tokio::join!(confirm(&env, &a, p4, &d4), confirm(&env, &a, p4, &d4));
    let (ok, other) = if r1.status == StatusCode::OK {
        (r1, r2)
    } else {
        (r2, r1)
    };
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
    assert_eq!(ok.body["status"], "confirmed");
    assert_eq!(ok.body["result"]["balance"], 40, "{}", ok.body);
    assert_err(&other, StatusCode::CONFLICT, "PROPOSAL_NOT_PENDING");
    assert_eq!(balance(&env, &a).await, 40);
    let r = get_proposal(&env, &a, p4).await;
    assert_eq!(r.body["status"], "confirmed");
    assert_eq!(r.body["result"], ok.body["result"]);
    let key: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM commands WHERE idempotency_key = 'proposal:' || $1::text",
    )
    .bind(p4)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(key, 1, "确认走命令执行路径，幂等键 proposal:<id>");
    let manual = apply(&env, &c, "c-build", &c_island, 1, sample_actions()).await;
    assert_eq!(manual.status, StatusCode::OK, "{}", manual.body);
    assert_eq!(
        history(&env, &a_island).await,
        history(&env, &c_island).await
    );
    let a_view = island(&env, &a, &a_island).await;
    let c_view = island(&env, &c, &c_island).await;
    for field in ["version", "buildings"] {
        assert_eq!(a_view[field], c_view[field], "{field}");
    }
    assert_eq!(a_view["shop"]["listing"], c_view["shop"]["listing"]);
    // 玩家不能自己用 proposal: 前缀的幂等键。
    let r = apply(
        &env,
        &a,
        &format!("proposal:{}", p4 + 100),
        &a_island,
        a_view["version"].as_i64().unwrap(),
        json!([{"type":"set_price","price":6}]),
    )
    .await;
    assert_err(&r, StatusCode::BAD_REQUEST, "IDEMPOTENCY_KEY_RESERVED");

    // 购买提案：B 确认后 A=45、B=95。
    let shop = a_view["shop"].clone();
    let buy = json!({"kind": "buy", "listingId": shop["listingId"], "expectedPrice": 5});
    let r = propose(&env, &b_auth, buy.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["preview"]["price"], 5, "{}", r.body);
    assert_eq!(r.body["preview"]["balanceAfter"], 95, "{}", r.body);
    let (pb, db) = (
        r.body["id"].as_i64().unwrap(),
        r.body["digest"].as_str().unwrap().to_owned(),
    );
    assert_eq!(balance(&env, &b).await, 100);
    let r = confirm(&env, &b, pb, &db).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(balance(&env, &a).await, 45);
    assert_eq!(balance(&env, &b).await, 95);
    // 改商品编号 → DIGEST_MISMATCH，不执行。
    let (pbt, dbt) = propose_ok(&env, &b_auth, buy.clone()).await;
    sqlx::query(
        "UPDATE proposals SET payload = jsonb_set(payload, '{listingId}', '999999') WHERE id = $1",
    )
    .bind(pbt)
    .execute(&env.pool)
    .await
    .unwrap();
    let before = snapshot(&env).await;
    let r = confirm(&env, &b, pbt, &dbt).await;
    assert_err(&r, StatusCode::CONFLICT, "DIGEST_MISMATCH");
    assert_eq!(snapshot(&env).await, before);
    assert_eq!(reject(&env, &b, pbt).await.status, StatusCode::OK);
    // 价格变化后确认 → PRICE_CHANGED，提案 failed，无变化。
    let (pb2, db2) = propose_ok(&env, &b_auth, buy.clone()).await;
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let r = apply(
        &env,
        &a,
        "a-price",
        &a_island,
        v,
        json!([{"type":"set_price","price":7}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let before = snapshot(&env).await;
    let r = confirm(&env, &b, pb2, &db2).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "PRICE_CHANGED");
    assert_eq!(snapshot(&env).await, before);
    let r = get_proposal(&env, &b, pb2).await;
    assert_eq!(r.body["status"], "failed", "{}", r.body);
    assert_eq!(r.body["result"]["code"], "PRICE_CHANGED", "{}", r.body);
    let r = confirm(&env, &b, pb2, &db2).await;
    assert_err(&r, StatusCode::CONFLICT, "PROPOSAL_NOT_PENDING");

    // 岛版本变化：A 先手动建了一棵树，再确认 → STATE_CHANGED、提案 failed、无变化。
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let (p5, d5) = propose_ok(
        &env,
        &a_auth,
        apply_proposal(&a_island, v, 10, json!([{"type":"restock","stock":1}])),
    )
    .await;
    let r = apply(
        &env,
        &a,
        "a-tree",
        &a_island,
        v,
        json!([{"type":"build","kind":"tree","x":6,"y":10}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let before = snapshot(&env).await;
    let r = confirm(&env, &a, p5, &d5).await;
    assert_err(&r, StatusCode::CONFLICT, "STATE_CHANGED");
    assert_eq!(snapshot(&env).await, before);
    let r = get_proposal(&env, &a, p5).await;
    assert_eq!(r.body["status"], "failed", "{}", r.body);
    assert_eq!(r.body["result"]["code"], "STATE_CHANGED", "{}", r.body);

    // 确认时复核 maxSpend：即使有人连摘要一起改小了上限，实际花费超出 → OVER_MAX_SPEND、failed、无变化。
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let (p6, _) = propose_ok(
        &env,
        &a_auth,
        apply_proposal(&a_island, v, 10, json!([{"type":"restock","stock":1}])),
    )
    .await;
    let d6: String = sqlx::query_scalar(
        "UPDATE proposals SET payload = jsonb_set(payload, '{maxSpend}', '0'),
                digest = sha256(convert_to(jsonb_set(payload, '{maxSpend}', '0')::text, 'UTF8'))
         WHERE id = $1 RETURNING encode(digest, 'hex')",
    )
    .bind(p6)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let before = snapshot(&env).await;
    let r = confirm(&env, &a, p6, &d6).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "OVER_MAX_SPEND");
    assert_eq!(snapshot(&env).await, before);
    let r = get_proposal(&env, &a, p6).await;
    assert_eq!(r.body["status"], "failed", "{}", r.body);
    assert_eq!(r.body["result"]["code"], "OVER_MAX_SPEND", "{}", r.body);

    // 手记提案：AI 写开张故事 → 预演不写库 → 本人确认后以本人名义记 note_written。
    let story = "今天小镇的第一家咖啡店开张了，橘猫拿铁五块一杯。";
    let note = |seq: i64, text: &str| json!({"kind": "note", "islandId": a_island, "aboutSeq": seq, "text": text});
    let r = propose(&env, &a_auth, note(9999, story)).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "EVENT_NOT_FOUND");
    let r = propose(&env, &a_auth, note(1, &"字".repeat(281))).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "INVALID_TEXT");
    let r = propose(&env, &b_auth, note(1, story)).await;
    assert_err(&r, StatusCode::FORBIDDEN, "NOT_OWNER");
    let proposals_before = proposal_count(&env).await;
    let before = snapshot(&env).await;
    let r = propose(&env, &a_auth, note(1, story)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body["preview"],
        json!({"spent": 0, "aboutSeq": 1, "text": story}),
        "{}",
        r.body
    );
    let (pn, dn) = (
        r.body["id"].as_i64().unwrap(),
        r.body["digest"].as_str().unwrap().to_owned(),
    );
    assert_eq!(proposal_count(&env).await, proposals_before + 1);
    assert_eq!(snapshot(&env).await, before);
    // 改正文 → DIGEST_MISMATCH。
    let (pnt, dnt) = propose_ok(&env, &a_auth, note(1, story)).await;
    sqlx::query(
        "UPDATE proposals SET payload = jsonb_set(payload, '{text}', '\"被改了\"') WHERE id = $1",
    )
    .bind(pnt)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = confirm(&env, &a, pnt, &dnt).await;
    assert_err(&r, StatusCode::CONFLICT, "DIGEST_MISMATCH");
    assert_eq!(snapshot(&env).await, before);
    assert_eq!(reject(&env, &a, pnt).await.status, StatusCode::OK);
    let r = confirm(&env, &a, pn, &dn).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["status"], "confirmed");
    let (kind, actor, body): (String, String, String) = sqlx::query_as(
        "SELECT e.type, p.nickname, c.body FROM events e
         JOIN players p ON p.id = e.actor_id
         JOIN content c ON c.island_id = e.island_id AND c.kind = 'note'
         WHERE e.island_id = $1 ORDER BY e.seq DESC LIMIT 1",
    )
    .bind(a_island.as_i64().unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        (kind.as_str(), actor.as_str(), body.as_str()),
        ("note_written", "阿橘", story)
    );
    let r = call_auth(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{a_island}/events"),
        &a_auth,
        None,
        None,
    )
    .await;
    assert!(r.body.to_string().contains(story), "{}", r.body);

    // 每人最多 3 个待确认：第 4 个 → TOO_MANY_PROPOSALS。
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let restock = apply_proposal(&a_island, v, 10, json!([{"type":"restock","stock":1}]));
    let mut pending = Vec::new();
    for _ in 0..3 {
        pending.push(propose_ok(&env, &a_auth, restock.clone()).await);
    }
    let r = propose(&env, &a_auth, restock.clone()).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "TOO_MANY_PROPOSALS");
    // B 的名额不受 A 影响。
    let r = propose(
        &env,
        &b_auth,
        json!({"kind": "buy", "listingId": shop["listingId"], "expectedPrice": 7}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    // 撤销凭据：同事务把它的 pending 提案全部置 revoked；确认 → AGENT_TOKEN_INVALID。
    let before = snapshot(&env).await;
    let r = call(
        &env.app,
        Method::POST,
        &format!("{GRANTS}/{a_grant}/revoke"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    for (id, digest) in &pending {
        let r = get_proposal(&env, &a, *id).await;
        assert_eq!(r.body["status"], "revoked", "{}", r.body);
        let r = confirm(&env, &a, *id, digest).await;
        assert_err(&r, StatusCode::CONFLICT, "AGENT_TOKEN_INVALID");
    }
    assert_eq!(get_proposal(&env, &a, p4).await.body["status"], "confirmed");
    assert_eq!(snapshot(&env).await, before);
    let r = propose(&env, &a_auth, restock).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_TOKEN_INVALID");
    // B 的提案不受 A 撤销影响。
    let r = call(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}?status=pending"),
        Some(&b),
        None,
        None,
    )
    .await;
    assert_eq!(r.body["items"].as_array().unwrap().len(), 1, "{}", r.body);

    cleanup(env).await;
}

/// 改造提案：AI 只能提交，预演按网页改造的规则（版本、归属、改造规则、每日改名额度），
/// 本人确认后走同一条改造路径，记 redesigned。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t06_redesign_proposals() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    let b = join(&env, "小白").await;
    for (cookie, key) in [(&a, "a-settle"), (&b, "b-settle")] {
        assert_eq!(settle(&env, cookie, key).await.status, StatusCode::OK);
    }
    let a_island = me(&env, &a).await["member"]["islandId"].clone();
    let r = apply(&env, &a, "a-build", &a_island, 1, sample_actions()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let (_, a_auth) = propose_token(&env, &a, "提案").await;
    let (_, b_auth) = propose_token(&env, &b, "B 的提案").await;
    let redesign = |v: i64, edit: Value| json!({"kind": "redesign", "islandId": a_island, "expectedVersion": v, "edit": edit});

    // 预演失败都不建提案：别人的岛、版本不对、规则不过（店铺不能拆）、没有变化。
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let paint = json!({"type": "paint", "x": 7, "y": 9, "tone": "mint"});
    let r = propose(&env, &b_auth, redesign(v, paint.clone())).await;
    assert_err(&r, StatusCode::FORBIDDEN, "NOT_OWNER");
    let r = propose(&env, &a_auth, redesign(v + 5, paint.clone())).await;
    assert_err(&r, StatusCode::CONFLICT, "STATE_CHANGED");
    let r = propose(
        &env,
        &a_auth,
        redesign(v, json!({"type": "remove", "x": 8, "y": 9})),
    )
    .await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    let r = propose(
        &env,
        &a_auth,
        redesign(
            v,
            json!({"type": "paint", "x": 7, "y": 9, "tone": "original"}),
        ),
    )
    .await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    assert_eq!(proposal_count(&env).await, 0);

    // 换色：预览写明所指建筑、不花钱，提交时什么都不写；确认后记 redesigned。
    let before = snapshot(&env).await;
    let r = propose(&env, &a_auth, redesign(v, paint.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body["preview"],
        json!({"spent": 0, "expectedVersion": v, "edit": paint,
               "building": {"kind": "tree", "name": null}}),
        "{}",
        r.body
    );
    assert_eq!(snapshot(&env).await, before);
    let (id, digest) = (
        r.body["id"].as_i64().unwrap(),
        r.body["digest"].as_str().unwrap().to_owned(),
    );
    let got = get_proposal(&env, &a, id).await;
    assert_eq!(got.body["kind"], "redesign", "{}", got.body);
    let r = confirm(&env, &a, id, &digest).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["result"]["version"], v + 1, "{}", r.body);
    let shown = island(&env, &a, &a_island).await;
    assert_eq!(shown["tones"]["7,9"], "mint", "{shown}");
    let (kind, actor, payload): (String, String, Value) = sqlx::query_as(
        "SELECT e.type, p.nickname, e.payload FROM events e JOIN players p ON p.id = e.actor_id
         WHERE e.island_id = $1 ORDER BY e.seq DESC LIMIT 1",
    )
    .bind(a_island.as_i64().unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((kind.as_str(), actor.as_str()), ("redesigned", "阿橘"));
    assert_eq!(payload["edit"], paint);

    // 改名：预览里是去掉首尾空白的名称；确认后同一个名称当天不能再改，再提案在预演时就被拒绝。
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let r = propose(
        &env,
        &a_auth,
        redesign(
            v,
            json!({"type": "rename", "target": "shop", "name": "  潮汐咖啡 "}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body["preview"]["edit"],
        json!({"type": "rename", "target": "shop", "name": "潮汐咖啡"})
    );
    let (id, digest) = (
        r.body["id"].as_i64().unwrap(),
        r.body["digest"].as_str().unwrap().to_owned(),
    );
    let r = confirm(&env, &a, id, &digest).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let shown = island(&env, &a, &a_island).await;
    assert_eq!(shown["shop"]["name"], "潮汐咖啡", "{shown}");
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let r = propose(
        &env,
        &a_auth,
        redesign(
            v,
            json!({"type": "rename", "target": "shop", "name": "云朵咖啡"}),
        ),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "RENAME_LIMIT");

    // 拆除：确认时岛已变（玩家自己在网页上改了别处）→ 提案 failed，不拆；按新版本重提后确认才拆。
    let remove = json!({"type": "remove", "x": 6, "y": 9});
    let (stale, stale_digest) = propose_ok(&env, &a_auth, redesign(v, remove.clone())).await;
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(&a),
        Some("a-pave"),
        Some(
            json!({"type": "redesign", "islandId": a_island, "expectedVersion": v,
                    "edit": {"type": "pave", "surface": "stone", "tiles": [[7, 10]]}}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let before = snapshot(&env).await;
    let r = confirm(&env, &a, stale, &stale_digest).await;
    assert_err(&r, StatusCode::CONFLICT, "STATE_CHANGED");
    assert_eq!(get_proposal(&env, &a, stale).await.body["status"], "failed");
    assert_eq!(snapshot(&env).await, before);
    let v = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let (id, digest) = propose_ok(&env, &a_auth, redesign(v, remove)).await;
    let r = confirm(&env, &a, id, &digest).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let shown = island(&env, &a, &a_island).await;
    let homes = shown["buildings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["kind"] == "home")
        .count();
    assert_eq!(homes, 0, "{shown}");

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t06_grant_list_keeps_every_active_grant() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    let (first_id, _) = new_token(&env, &a, "最早的").await;
    // 再造 55 个，并把它们直接标为已撤销：最早那个仍有效，必须还能在列表里看到。
    for i in 0..55 {
        new_token(&env, &a, &format!("g{i}")).await;
    }
    sqlx::query("UPDATE agent_grants SET revoked_at = now() WHERE id <> $1")
        .bind(first_id.as_i64().unwrap())
        .execute(&env.pool)
        .await
        .unwrap();
    let r = call(&env.app, Method::GET, GRANTS, Some(&a), None, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let items = r.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 51, "50 个最近的 + 更早的有效凭据");
    assert!(
        items
            .iter()
            .any(|g| g["id"] == first_id && g["revokedAt"].is_null())
    );
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn artifact_two_players_contract() {
    let env = setup().await;
    let a = join(&env, "松岛").await;
    let b = join(&env, "访客").await;
    assert_eq!(settle(&env, &a, "a-start").await.status, StatusCode::OK);
    assert_eq!(settle(&env, &b, "b-start").await.status, StatusCode::OK);
    let id = me(&env, &a).await["member"]["islandId"].clone();
    let path = format!("/api/v1/islands/{id}/artifact");
    let read = || call(&env.app, Method::GET, &path, Some(&b), None, None);
    let (_, auth) = propose_token(&env, &a, "作品").await;
    let art = |v, rev, title: &str| json!({"kind":"artifact","islandId":id,"expectedVersion":v,"expectedRevision":rev,"title":title,"description":"潮汐记录","format":"markdown","content":"# 今晚涨潮"});
    assert!(
        propose(&env, &auth, art(1, 0, "无建筑"))
            .await
            .status
            .is_client_error()
    );
    let build = apply(
        &env,
        &a,
        "build-a",
        &id,
        1,
        json!([{"type":"build","kind":"studio","x":6,"y":9}]),
    )
    .await;
    assert_eq!(build.status, StatusCode::OK, "{}", build.body);
    let v = island(&env, &a, &id).await["version"].as_i64().unwrap();
    let start = me(&env, &a).await["member"]["balance"].clone();
    let (one, d1) = propose_ok(&env, &auth, art(v, 0, "第一期")).await;
    let (two, d2) = propose_ok(&env, &auth, art(v, 0, "第二期")).await;
    assert_eq!(read().await.body, json!({"revision":0,"artifact":null}));
    assert!(confirm(&env, &b, one, &d1).await.status.is_client_error());
    let (c1, c2) = tokio::join!(confirm(&env, &a, one, &d1), confirm(&env, &a, two, &d2));
    assert_ne!(
        c1.status.is_success(),
        c2.status.is_success(),
        "{} {}",
        c1.body,
        c2.body
    );
    let r = read().await;
    assert_eq!(r.body["revision"], 1);
    assert_eq!(
        r.body["artifact"]["title"],
        if c1.status.is_success() {
            "第一期"
        } else {
            "第二期"
        }
    );
    assert_eq!(r.body["artifact"]["content"], "# 今晚涨潮");
    let url = format!("{path}/withdraw");
    let remove = |cookie, rev| {
        call(
            &env.app,
            Method::POST,
            &url,
            Some(cookie),
            None,
            Some(json!({"expectedRevision":rev})),
        )
    };
    assert!(remove(&b, 1).await.status.is_client_error());
    assert!(remove(&a, 0).await.status.is_client_error());
    assert_eq!(read().await.body, r.body);
    assert_eq!(remove(&a, 1).await.status, StatusCode::OK);
    assert_eq!(read().await.body, json!({"revision":2,"artifact":null}));
    assert_eq!(me(&env, &a).await["member"]["balance"], start);
    cleanup(env).await;
}
