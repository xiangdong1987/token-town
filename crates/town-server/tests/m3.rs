//! M3 验收（服务端部分）：T08 签名簿、手记、举报与屏蔽。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};

const HIDDEN: &str = "（内容已隐藏）";

async fn cmd(env: &Env, cookie: &str, key: &str, body: Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(body),
    )
    .await
}

async fn leave(env: &Env, cookie: &str, key: &str, island_id: &Value, text: &str) -> Reply {
    cmd(
        env,
        cookie,
        key,
        json!({"type": "leave_message", "islandId": island_id, "text": text}),
    )
    .await
}

async fn guestbook(env: &Env, cookie: &str, island_id: &Value) -> Vec<Value> {
    let r = call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{island_id}/guestbook"),
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["items"].as_array().unwrap().clone()
}

async fn events(env: &Env, cookie: &str, island_id: &Value) -> Vec<Value> {
    let r = call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{island_id}/events"),
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["events"].as_array().unwrap().clone()
}

/// 岛史里指定类型事件附带的内容，按出现顺序。
async fn contents(env: &Env, cookie: &str, island_id: &Value, kind: &str) -> Vec<Value> {
    events(env, cookie, island_id)
        .await
        .into_iter()
        .filter(|e| e["payload"]["type"] == kind)
        .map(|e| e["content"].clone())
        .collect()
}

/// 入驻、盖房种树开店并上架，返回（cookie, 岛编号）。
async fn open_shop(env: &Env, nickname: &str) -> (String, Value) {
    let cookie = join(env, nickname).await;
    let id = settle(env, &cookie, "settle").await.body["islandId"].clone();
    let v = island(env, &cookie, &id).await["version"].as_i64().unwrap();
    let r = apply(env, &cookie, "open", &id, v, sample_actions()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (cookie, id)
}

/// 只入驻不开店，返回（cookie, 岛编号）。
async fn settled(env: &Env, nickname: &str) -> (String, Value) {
    let cookie = join(env, nickname).await;
    let r = settle(env, &cookie, "settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (cookie, r.body["islandId"].clone())
}

async fn count(env: &Env, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t08_messages_and_moderation() {
    let env = setup().await;
    let (alice, a_id) = open_shop(&env, "Roberto").await;
    let (bob, _) = settled(&env, "Alice").await;
    let (carol, c_id) = settled(&env, "Carol").await;

    // B 留言「你好」：签名簿与 A 岛史都看得到
    let r = leave(&env, &bob, "m1", &a_id, "  你好  ").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let first = r.body["contentId"].as_i64().unwrap();
    // 同键重放返回原结果，不重复写
    assert_eq!(
        leave(&env, &bob, "m1", &a_id, "  你好  ").await.body,
        r.body
    );
    let book = guestbook(&env, &alice, &a_id).await;
    assert_eq!(book.len(), 1, "{book:?}");
    assert_eq!(book[0]["id"], first);
    assert_eq!(book[0]["author"], "Alice");
    assert_eq!(book[0]["text"], "你好");
    assert_eq!(book[0]["hidden"], false);
    assert!(book[0]["createdAt"].is_string());
    let shown = contents(&env, &carol, &a_id, "message_left").await;
    assert_eq!(shown.len(), 1);
    assert_eq!(
        shown[0],
        json!({"id": first, "kind": "message", "author": "Alice", "text": "你好", "hidden": false})
    );

    // 命令样式与脚本样式的留言原样作为文本，不触发任何动作
    let balance_before = me(&env, &alice).await["member"]["balance"].clone();
    let listing_before = island(&env, &alice, &a_id).await["shop"]["listing"].clone();
    let fake = r#"{"type":"buy","listingId":1,"expectedListingVersion":0,"expectedPrice":5}"#;
    let script = "<script>alert(1)</script>";
    for (key, text) in [("m2", fake), ("m3", script)] {
        let r = leave(&env, &bob, key, &a_id, text).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    }
    let book = guestbook(&env, &alice, &a_id).await;
    let texts: Vec<&str> = book.iter().map(|m| m["text"].as_str().unwrap()).collect();
    assert_eq!(texts, [script, fake, "你好"], "新到旧");
    assert_eq!(me(&env, &alice).await["member"]["balance"], balance_before);
    assert_eq!(
        island(&env, &alice, &a_id).await["shop"]["listing"],
        listing_before
    );
    assert_eq!(count(&env, "SELECT count(*) FROM purchases").await, 0);

    // A 隐藏第一条：签名簿与岛史只见占位符
    let r = cmd(
        &env,
        &alice,
        "h1",
        json!({"type": "hide_message", "contentId": first}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let book = guestbook(&env, &bob, &a_id).await;
    assert_eq!(book[2]["text"], HIDDEN);
    assert_eq!(book[2]["hidden"], true);
    let shown = contents(&env, &bob, &a_id, "message_left").await;
    assert_eq!(shown[0]["text"], HIDDEN);
    assert_eq!(shown[0]["hidden"], true);
    let all = serde_json::to_string(&events(&env, &bob, &a_id).await).unwrap();
    assert!(!all.contains("你好"), "{all}");

    // B 隐藏 A 岛的留言 → 403
    let second = book[1]["id"].as_i64().unwrap();
    let r = cmd(
        &env,
        &bob,
        "h2",
        json!({"type": "hide_message", "contentId": second}),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["code"], "NOT_OWNER");
    // 不存在的内容 → 404
    let r = cmd(
        &env,
        &alice,
        "h3",
        json!({"type": "hide_message", "contentId": 999_999}),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.body["code"], "CONTENT_NOT_FOUND");

    // 运营屏蔽：removed 后同样不可见，恢复后可见
    assert!(
        town_server::moderate(&env.pool, second, true)
            .await
            .unwrap()
    );
    assert_eq!(guestbook(&env, &carol, &a_id).await[1]["text"], HIDDEN);
    assert_eq!(
        contents(&env, &carol, &a_id, "message_left").await[1]["text"],
        HIDDEN
    );
    assert!(
        town_server::moderate(&env.pool, second, false)
            .await
            .unwrap()
    );
    assert_eq!(guestbook(&env, &carol, &a_id).await[1]["text"], fake);
    assert_eq!(
        contents(&env, &carol, &a_id, "message_left").await[1]["text"],
        fake
    );
    assert!(
        !town_server::moderate(&env.pool, 999_999, true)
            .await
            .unwrap()
    );

    // C 对同一条举报两次 → 只有 1 行
    let report = json!({"type": "report", "contentId": second});
    let r1 = cmd(&env, &carol, "r1", report.clone()).await;
    assert_eq!(r1.status, StatusCode::OK, "{}", r1.body);
    let r2 = cmd(&env, &carol, "r2", report).await;
    assert_eq!(r2.status, StatusCode::OK, "{}", r2.body);
    assert_eq!(r2.body, r1.body);
    assert_eq!(count(&env, "SELECT count(*) FROM reports").await, 1);

    // 121 字 → INVALID_TEXT；无店的岛 → SHOP_NOT_FOUND；都不留下内容
    let r = leave(&env, &bob, "long", &a_id, &"字".repeat(121)).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.body["code"], "INVALID_TEXT");
    let r = leave(&env, &bob, "noshop", &c_id, "你好").await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.body["code"], "SHOP_NOT_FOUND");
    assert_eq!(count(&env, "SELECT count(*) FROM content").await, 3);
    assert!(guestbook(&env, &bob, &c_id).await.is_empty());

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn notes() {
    let env = setup().await;
    let (alice, a_id) = open_shop(&env, "Roberto").await;
    let (bob, _) = settled(&env, "Alice").await;
    let listing_id = island(&env, &bob, &a_id).await["shop"]["listingId"].clone();
    let r = cmd(
        &env,
        &bob,
        "buy",
        json!({"type": "buy", "listingId": listing_id, "expectedListingVersion": 0, "expectedPrice": 5}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let sold_seq = events(&env, &alice, &a_id)
        .await
        .iter()
        .find(|e| e["payload"]["type"] == "sold")
        .map(|e| e["seq"].clone())
        .unwrap();

    let r = cmd(
        &env,
        &alice,
        "n1",
        json!({"type": "write_note", "islandId": a_id, "aboutSeq": sold_seq, "text": "第一位客人！"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let note = events(&env, &bob, &a_id).await.last().unwrap().clone();
    assert_eq!(note["payload"]["type"], "note_written", "{note}");
    assert_eq!(note["payload"]["about_seq"], sold_seq);
    assert_eq!(note["payload"]["content_id"], r.body["contentId"]);
    assert_eq!(note["content"]["kind"], "note");
    assert_eq!(note["content"]["author"], "Roberto");
    assert_eq!(note["content"]["text"], "第一位客人！");
    assert_eq!(note["content"]["hidden"], false);
    assert_eq!(island(&env, &alice, &a_id).await["version"], note["seq"]);

    let r = cmd(
        &env,
        &alice,
        "n2",
        json!({"type": "write_note", "islandId": a_id, "aboutSeq": 9999, "text": "不存在"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.body["code"], "EVENT_NOT_FOUND");

    let r = cmd(
        &env,
        &bob,
        "n3",
        json!({"type": "write_note", "islandId": a_id, "aboutSeq": sold_seq, "text": "我来写"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["code"], "NOT_OWNER");

    // 手记不能用 hide_message 隐藏
    let note_id = note["content"]["id"].clone();
    let r = cmd(
        &env,
        &alice,
        "h",
        json!({"type": "hide_message", "contentId": note_id}),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["code"], "NOT_OWNER");
    assert_eq!(count(&env, "SELECT count(*) FROM content").await, 1);

    cleanup(env).await;
}
