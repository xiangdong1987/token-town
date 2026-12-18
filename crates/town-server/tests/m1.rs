//! M1 验收：T01（入驻与权限）、T02（建造校验、余额与持久化）。
//!
//! 需要 PostgreSQL。设置 TOWN_TEST_DATABASE_URL（有建库权限的账号）后运行：
//! `cargo test -p town-server -- --include-ignored`。每个测试新建一个独立数据库。

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const NEEDS_DB: &str = "需要 PostgreSQL：设置 TOWN_TEST_DATABASE_URL 后加 --include-ignored";

struct Env {
    db_url: String,
    pool: PgPool,
    app: Router,
}

async fn boot(db_url: &str) -> (PgPool, Router) {
    let pool = town_server::connect(db_url).await.unwrap();
    let state = town_server::prepare(pool.clone(), 20261218).await.unwrap();
    (pool, town_server::app(state, None))
}

/// 测试通过后删除临时库；失败时保留以便排查。
async fn cleanup(env: Env) {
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

async fn setup() -> Env {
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

struct Reply {
    status: StatusCode,
    body: Value,
    cookie: Option<String>,
}

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    key: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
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
async fn join(env: &Env, nickname: &str) -> String {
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

async fn settle(env: &Env, cookie: &str, key: &str) -> Reply {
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

async fn me(env: &Env, cookie: &str) -> Value {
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

async fn island(env: &Env, cookie: &str, id: &Value) -> Value {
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

async fn apply(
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

fn sample_actions() -> Value {
    json!([
        {"type":"build","kind":"home","x":6,"y":9},
        {"type":"build","kind":"tree","x":7,"y":9},
        {"type":"build","kind":"shop","x":8,"y":9,"name":"Fufu Coffee","ref":"shop1"},
        {"type":"list","shopRef":"shop1","name":"橘猫拿铁","icon":"coffee","price":5,"stock":5}
    ])
}

async fn settle_grants(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ledger WHERE reason = 'settle'")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t01_settle_is_idempotent_and_visitors_cannot_build() {
    let env = setup().await;

    // 未登录不能进入
    let r = call(&env.app, Method::GET, "/api/v1/me", None, None, None).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    let alice = join(&env, "Roberto").await;
    let bob = join(&env, "Alice").await;
    assert_eq!(me(&env, &alice).await["member"], Value::Null);
    assert_eq!(me(&env, &alice).await["worldDay"], 1);

    // 同一键重放、换键重复、并发入驻，都只发一次 100 币
    let first = settle(&env, &alice, "s-1").await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["balance"], 100);
    let replay = settle(&env, &alice, "s-1").await;
    assert_eq!(replay.body, first.body);
    let again = settle(&env, &alice, "s-2").await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.body["balance"], 100);
    let concurrent = futures::future::join_all((0..6).map(|i| {
        let key = format!("bob-{i}");
        let env = &env;
        let bob = bob.clone();
        async move { settle(env, &bob, &key).await.status }
    }))
    .await;
    assert!(
        concurrent.iter().all(|s| *s == StatusCode::OK),
        "{concurrent:?}"
    );
    assert_eq!(settle_grants(&env).await, 2);
    assert_eq!(me(&env, &bob).await["member"]["balance"], 100);

    // 同一键换内容
    let conflict = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(&alice),
        Some("s-1"),
        Some(json!({"type":"apply","islandId":1,"expectedVersion":0,"actions":[]})),
    )
    .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.body["code"], "IDEMPOTENCY_CONFLICT");

    // 邀请码只能用一次
    let code = town_server::create_invites(&env.pool, 1)
        .await
        .unwrap()
        .remove(0);
    let ok = call(
        &env.app,
        Method::POST,
        "/api/v1/invites/redeem",
        None,
        None,
        Some(json!({"code": code, "nickname": "C"})),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);
    let reused = call(
        &env.app,
        Method::POST,
        "/api/v1/invites/redeem",
        None,
        None,
        Some(json!({"code": code, "nickname": "D"})),
    )
    .await;
    assert_eq!(reused.status, StatusCode::FORBIDDEN);
    assert_eq!(reused.body["code"], "INVITE_INVALID");

    // 访客能看，不能建造或预览
    let alice_island = me(&env, &alice).await["member"]["islandId"].clone();
    let visit = island(&env, &bob, &alice_island).await;
    assert_eq!(visit["isOwner"], false);
    assert_eq!(visit["owner"]["nickname"], "Roberto");
    let r = apply(
        &env,
        &bob,
        "b-build",
        &alice_island,
        visit["version"].as_i64().unwrap(),
        json!([{"type":"build","kind":"tree","x":6,"y":9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["code"], "NOT_OWNER");
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{alice_island}/preview"),
        Some(&bob),
        None,
        Some(json!({"actions": sample_actions()})),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(
        island(&env, &alice, &alice_island).await["buildings"],
        json!([])
    );
    assert_eq!(me(&env, &bob).await["member"]["balance"], 100);

    // 两座岛都出现在世界目录
    let list = call(
        &env.app,
        Method::GET,
        "/api/v1/islands",
        Some(&bob),
        None,
        None,
    )
    .await;
    assert_eq!(list.body["islands"].as_array().unwrap().len(), 2);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t02_invalid_batches_change_nothing_and_sample_survives_restart() {
    let env = setup().await;
    let alice = join(&env, "Roberto").await;
    let settled = settle(&env, &alice, "settle").await.body;
    let id = settled["islandId"].clone();
    let before = island(&env, &alice, &id).await;
    let v0 = before["version"].as_i64().unwrap();

    let river = {
        let rows = before["terrain"].as_array().unwrap();
        let (y, row) = rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.as_str().unwrap().contains('='))
            .unwrap();
        (row.as_str().unwrap().find('=').unwrap(), y)
    };
    let bad_batches = [
        (
            json!([{"type":"build","kind":"tree","x":6,"y":9},{"type":"build","kind":"home","x":river.0,"y":river.1}]),
            "NOT_BUILDABLE",
        ),
        (
            json!([{"type":"build","kind":"home","x":32,"y":3}]),
            "OUT_OF_BOUNDS",
        ),
        (
            json!([{"type":"build","kind":"home","x":6,"y":9},{"type":"build","kind":"tree","x":6,"y":9}]),
            "OCCUPIED",
        ),
        (
            json!([{"type":"build","kind":"home","x":6,"y":9},{"type":"build","kind":"home","x":6,"y":10}]),
            "LIMIT_REACHED",
        ),
    ];
    for (i, (actions, code)) in bad_batches.into_iter().enumerate() {
        let preview = call(
            &env.app,
            Method::POST,
            &format!("/api/v1/islands/{id}/preview"),
            Some(&alice),
            None,
            Some(json!({"actions": actions.clone()})),
        )
        .await;
        assert_eq!(
            preview.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            preview.body
        );
        assert_eq!(preview.body["code"], code);
        let r = apply(&env, &alice, &format!("bad-{i}"), &id, v0, actions).await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r.body);
        assert_eq!(r.body["code"], code);
    }
    let unchanged = island(&env, &alice, &id).await;
    assert_eq!(unchanged, before);
    assert_eq!(me(&env, &alice).await["member"]["balance"], 100);

    // 超支：8 项以内最多花 85，从 100 起步无法超支，所以把另一名玩家的余额直接设为 10
    let bob = join(&env, "Alice").await;
    let bob_island = settle(&env, &bob, "settle").await.body["islandId"].clone();
    sqlx::query("UPDATE memberships SET balance = 10 WHERE player_id = (SELECT owner_id FROM islands WHERE id = $1)")
        .bind(bob_island.as_i64().unwrap())
        .execute(&env.pool)
        .await
        .unwrap();
    let bob_before = island(&env, &bob, &bob_island).await;
    let r = apply(
        &env,
        &bob,
        "over",
        &bob_island,
        1,
        json!([{"type":"build","kind":"home","x":6,"y":9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.body["code"], "INSUFFICIENT_FUNDS");
    assert_eq!(island(&env, &bob, &bob_island).await, bob_before);
    assert_eq!(me(&env, &bob).await["member"]["balance"], 10);

    // 预览给出逐项花费和剩余
    let preview = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{id}/preview"),
        Some(&alice),
        None,
        Some(json!({"actions": sample_actions()})),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.body);
    assert_eq!(preview.body["spent"], 60);
    assert_eq!(preview.body["balanceAfter"], 40);
    assert_eq!(preview.body["costs"], json!([20, 5, 30, 5]));

    // 版本过期要重新预览
    let stale = apply(&env, &alice, "stale", &id, v0 + 7, sample_actions()).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(stale.body["code"], "STATE_CHANGED");

    // 执行示例
    let done = apply(&env, &alice, "open", &id, v0, sample_actions()).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    assert_eq!(done.body["balance"], 40);
    assert_eq!(
        apply(&env, &alice, "open", &id, v0, sample_actions())
            .await
            .body,
        done.body
    );
    assert_eq!(me(&env, &alice).await["member"]["balance"], 40);

    // 重启：丢掉连接池和路由，用同一数据库重新启动
    let db_url = env.db_url.clone();
    env.pool.close().await;
    let (pool, app) = boot(&db_url).await;
    let env = Env { db_url, pool, app };
    assert_eq!(me(&env, &alice).await["member"]["balance"], 40);
    let after = island(&env, &alice, &id).await;
    assert_eq!(after["buildings"].as_array().unwrap().len(), 3);
    assert_eq!(after["shop"]["name"], "Fufu Coffee");
    assert_eq!(after["shop"]["listing"]["stock"], 5);
    assert_eq!(after["shop"]["listing"]["name"], "橘猫拿铁");

    // 岛史：入驻 + 3 次建造 + 开张 + 上架，序号连续
    let events = call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{id}/events"),
        Some(&alice),
        None,
        None,
    )
    .await
    .body;
    let kinds: Vec<_> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["payload"]["type"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        kinds,
        [
            "settled",
            "built",
            "built",
            "built",
            "shop_opened",
            "listed"
        ]
    );
    let seqs: Vec<_> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["seq"].as_i64().unwrap())
        .collect();
    assert_eq!(seqs, [1, 2, 3, 4, 5, 6]);
    assert_eq!(after["version"], 6);

    // 账本：入驻 +100，建设 -60，余额与账本一致
    let sum: i64 = sqlx::query_scalar(
        "SELECT sum(delta)::BIGINT FROM ledger WHERE player_id = (SELECT owner_id FROM islands WHERE id = $1)",
    )
    .bind(id.as_i64().unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(sum, 40);
    cleanup(env).await;
}
