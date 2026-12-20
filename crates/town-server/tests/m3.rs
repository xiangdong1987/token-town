//! M3 验收（服务端部分）：T07 回放与镇志、T08 签名簿、手记、举报与屏蔽、离线摘要。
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

    // 运营 show 只恢复 removed：岛主自己隐藏的留言不会被恢复
    assert!(
        !town_server::moderate(&env.pool, first, false)
            .await
            .unwrap()
    );
    assert_eq!(guestbook(&env, &carol, &a_id).await[2]["text"], HIDDEN);
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM content WHERE status = 'hidden_by_owner'"
        )
        .await,
        1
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

async fn get(env: &Env, cookie: &str, uri: &str) -> Reply {
    call(&env.app, Method::GET, uri, Some(cookie), None, None).await
}

async fn at_seq(env: &Env, cookie: &str, island_id: &Value, seq: i64) -> Reply {
    get(
        env,
        cookie,
        &format!("/api/v1/islands/{island_id}?atSeq={seq}"),
    )
    .await
}

async fn chronicle(env: &Env, cookie: &str) -> Vec<Value> {
    let r = get(env, cookie, "/api/v1/chronicle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["items"].as_array().unwrap().clone()
}

async fn buy(env: &Env, cookie: &str, key: &str, island_id: &Value) -> Reply {
    let shop = island(env, cookie, island_id).await["shop"].clone();
    cmd(
        env,
        cookie,
        key,
        json!({
            "type": "buy",
            "listingId": shop["listingId"],
            "expectedListingVersion": shop["listingVersion"],
            "expectedPrice": shop["listing"]["price"],
        }),
    )
    .await
}

/// 本岛第一条满足条件的事件序号。
async fn seq_of(env: &Env, cookie: &str, island_id: &Value, f: impl Fn(&Value) -> bool) -> i64 {
    events(env, cookie, island_id)
        .await
        .into_iter()
        .find(|e| f(&e["payload"]))
        .and_then(|e| e["seq"].as_i64())
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t07_replay_and_chronicle() {
    let env = setup().await;
    // 与示例相同，但商品带描述（上架事件不记描述，回放要从当前商品补上）
    let alice = join(&env, "Roberto").await;
    let a_id = settle(&env, &alice, "settle").await.body["islandId"].clone();
    let mut actions = sample_actions();
    actions[3]["description"] = json!("手冲，加一点猫");
    let v = island(&env, &alice, &a_id).await["version"]
        .as_i64()
        .unwrap();
    let r = apply(&env, &alice, "open", &a_id, v, actions).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let (bob, b_id) = settled(&env, "Alice").await;
    let r = buy(&env, &bob, "b1", &a_id).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let current = island(&env, &bob, &a_id).await;
    let version = current["version"].as_i64().unwrap();
    let shop_built = seq_of(&env, &bob, &a_id, |p| {
        p["type"] == "built" && p["kind"] == "shop"
    })
    .await;
    let listed = seq_of(&env, &bob, &a_id, |p| p["type"] == "listed").await;

    // 开店前：没有店，但已有住宅与树
    let r = at_seq(&env, &bob, &a_id, shop_built - 1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["shop"], Value::Null, "{}", r.body);
    assert_eq!(r.body["replayAtSeq"], shop_built - 1);
    assert_eq!(r.body["readOnly"], true);
    assert_eq!(r.body["terrain"], current["terrain"]);
    assert_eq!(r.body["buildings"].as_array().unwrap().len(), 2);

    // 上架时：库存 5，描述取自当前商品
    let r = at_seq(&env, &bob, &a_id, listed).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["shop"]["listing"]["stock"], 5, "{}", r.body);
    assert_eq!(r.body["shop"]["listing"]["description"], "手冲，加一点猫");
    assert_eq!(r.body["shop"]["name"], "Fufu Coffee");

    // 现在：库存 4，与当前岛的地图、建筑、商品一致
    let r = at_seq(&env, &bob, &a_id, version).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["shop"]["listing"]["stock"], 4);
    assert_eq!(r.body["shop"]["listing"], current["shop"]["listing"]);
    assert_eq!(r.body["buildings"], current["buildings"]);
    assert_eq!(r.body["owner"], current["owner"]);
    assert_eq!(r.body["isOwner"], false);

    // 越界与非正 → 422
    for n in [0, -1, version + 1] {
        let r = at_seq(&env, &bob, &a_id, n).await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "atSeq={n}");
        assert_eq!(r.body["code"], "SEQ_OUT_OF_RANGE");
    }

    // 回放不写库：再取当前岛与之前完全一致
    assert_eq!(island(&env, &bob, &a_id).await, current);
    assert_eq!(island(&env, &alice, &a_id).await["version"], version);

    // 镇志：A 岛三类各一条，B 岛（只入驻）没有，整体无重复
    let items = chronicle(&env, &bob).await;
    let mine: Vec<&Value> = items.iter().filter(|i| i["islandId"] == a_id).collect();
    let mut kinds: Vec<&str> = mine.iter().map(|i| i["type"].as_str().unwrap()).collect();
    kinds.sort();
    assert_eq!(
        kinds,
        ["first_home", "first_sale", "first_shop"],
        "{items:?}"
    );
    assert!(items.iter().all(|i| i["islandId"] != b_id), "{items:?}");
    let mut ids: Vec<i64> = items
        .iter()
        .map(|i| i["eventId"].as_i64().unwrap())
        .collect();
    ids.dedup();
    assert_eq!(ids.len(), items.len());
    let text = |kind: &str| {
        mine.iter()
            .find(|i| i["type"] == kind)
            .map(|i| i["text"].clone())
            .unwrap()
    };
    assert_eq!(text("first_home"), "Roberto 建了第一座住宅");
    assert_eq!(text("first_shop"), "Fufu Coffee 开张");
    assert_eq!(text("first_sale"), "Fufu Coffee 卖出第一件：橘猫拿铁");
    assert!(mine.iter().all(|i| i["ownerNickname"] == "Roberto"));
    assert!(mine.iter().all(|i| i["occurredAt"].is_string()));
    // 倒序：卖出在开张之前列出
    let pos = |kind: &str| {
        items
            .iter()
            .position(|i| i["islandId"] == a_id && i["type"] == kind)
            .unwrap()
    };
    assert!(pos("first_sale") < pos("first_shop"));
    // 游标：before 最后一条 → 空
    let last = items.last().unwrap()["eventId"].clone();
    let r = get(&env, &bob, &format!("/api/v1/chronicle?before={last}")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(r.body["items"].as_array().unwrap().is_empty(), "{}", r.body);
    let first = items[0]["eventId"].clone();
    let r = get(&env, &bob, &format!("/api/v1/chronicle?before={first}")).await;
    assert_eq!(r.body["items"].as_array().unwrap().len(), items.len() - 1);

    // 再卖一杯：镇志条数不变
    let r = buy(&env, &bob, "b2", &a_id).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(chronicle(&env, &alice).await, items);

    cleanup(env).await;
}

async fn summary(env: &Env, cookie: &str) -> Value {
    let r = get(env, cookie, "/api/v1/me/summary").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

async fn mark_read(env: &Env, cookie: &str, island_id: &Value, seq: i64) -> Reply {
    call(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{island_id}/read"),
        Some(cookie),
        None,
        Some(json!({"seq": seq})),
    )
    .await
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn offline_summary() {
    let env = setup().await;
    let (alice, a_id) = open_shop(&env, "Roberto").await;
    let (bob, _) = settled(&env, "Alice").await;
    let version = island(&env, &alice, &a_id).await["version"]
        .as_i64()
        .unwrap();

    // 读到当前（超出当前版本的序号按当前版本记）
    let r = mark_read(&env, &alice, &a_id, version + 100).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["lastSeq"], version);
    let s = summary(&env, &alice).await;
    assert_eq!(s["islandId"], a_id);
    assert_eq!(s["lastReadSeq"], version);
    assert_eq!(s["currentSeq"], version);
    assert_eq!(s["counts"], json!({}));
    assert!(s["recent"].as_array().unwrap().is_empty());

    // 岛主自己的操作不算「错过的事」：调价后摘要仍为空
    let r = apply(
        &env,
        &alice,
        "price",
        &a_id,
        version,
        json!([{"type": "set_price", "price": 6}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let s = summary(&env, &alice).await;
    assert_eq!(s["currentSeq"], version + 1, "{s}");
    assert_eq!(s["lastReadSeq"], version);
    assert_eq!(s["counts"], json!({}), "{s}");
    assert!(s["recent"].as_array().unwrap().is_empty(), "{s}");

    // B 购买并留言
    let r = buy(&env, &bob, "b1", &a_id).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = leave(&env, &bob, "m1", &a_id, "好喝").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let message = r.body["contentId"].as_i64().unwrap();
    let s = summary(&env, &alice).await;
    let now = island(&env, &alice, &a_id).await["version"]
        .as_i64()
        .unwrap();
    assert_eq!(s["currentSeq"], now);
    assert_eq!(s["lastReadSeq"], version);
    assert_eq!(s["counts"]["sold"], 1, "{s}");
    assert_eq!(s["counts"]["message_left"], 1, "{s}");
    let recent = s["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 2, "{s}");
    assert_eq!(recent[0]["payload"]["type"], "message_left", "新到旧");
    assert_eq!(recent[0]["content"]["text"], "好喝");
    assert_eq!(recent[1]["payload"]["type"], "sold");

    // 被屏蔽的留言在摘要里只有占位符
    assert!(
        town_server::moderate(&env.pool, message, true)
            .await
            .unwrap()
    );
    let s = summary(&env, &alice).await;
    assert_eq!(s["recent"][0]["content"]["text"], HIDDEN);
    assert!(!s.to_string().contains("好喝"), "{s}");

    // 摘要是只读的：再取一次不变
    assert_eq!(summary(&env, &alice).await, s);

    // 标记已读 → 计数清零；更小的序号不回退
    let r = mark_read(&env, &alice, &a_id, now).await;
    assert_eq!(r.body["lastSeq"], now);
    let s = summary(&env, &alice).await;
    assert_eq!(s["lastReadSeq"], now);
    assert_eq!(s["counts"], json!({}));
    assert!(s["recent"].as_array().unwrap().is_empty());
    let r = mark_read(&env, &alice, &a_id, 1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["lastSeq"], now);
    assert_eq!(summary(&env, &alice).await["lastReadSeq"], now);

    // 不存在的岛 → 404；未入驻 → 403
    let r = mark_read(&env, &alice, &json!(999_999), 1).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let stranger = join(&env, "Dora").await;
    let r = mark_read(&env, &stranger, &a_id, 1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["code"], "NOT_MEMBER");
    // 已登录但还没入驻：空摘要
    let r = get(&env, &stranger, "/api/v1/me/summary").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body,
        json!({"islandId": null, "lastReadSeq": 0, "currentSeq": 0, "counts": {}, "recent": [],
               "awards": [], "awardCursor": 0})
    );

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn stream_notifies_after_commit() {
    use std::time::Duration;
    let env = setup().await;
    let (a, a_island) = open_shop(&env, "阿岚").await;
    let (b, b_island) = settled(&env, "小布").await;

    // 未登录不能订阅
    let r = get(&env, "", "/api/v1/stream").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    let mut body = open_stream(&env, &a).await;
    let mut buf = String::new();

    // B 购买：A 收到卖家岛与买家岛各一条，版本与接口一致
    let shop = island(&env, &b, &a_island).await["shop"].clone();
    let order = json!({
        "type": "buy",
        "listingId": shop["listingId"],
        "expectedListingVersion": shop["listingVersion"],
        "expectedPrice": shop["listing"]["price"],
    });
    let r = cmd(&env, &b, "buy1", order.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let mut got = std::collections::BTreeMap::new();
    for _ in 0..2 {
        let (name, data) = next_event(&mut body, &mut buf, Duration::from_secs(5))
            .await
            .expect("5 秒内收到事件");
        assert_eq!(name, "island");
        assert_eq!(
            data.as_object().unwrap().len(),
            2,
            "只含 islandId 与 version：{data}"
        );
        got.insert(
            data["islandId"].as_i64().unwrap(),
            data["version"].as_i64().unwrap(),
        );
    }
    for id in [&a_island, &b_island] {
        let v = island(&env, &a, id).await["version"].as_i64().unwrap();
        assert_eq!(got.get(&id.as_i64().unwrap()), Some(&v), "{got:?}");
    }

    // 同键重放：返回原结果，不发新事件
    let r = cmd(&env, &b, "buy1", order).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(
        next_event(&mut body, &mut buf, Duration::from_millis(300))
            .await
            .is_none()
    );

    // 失败购买（售罄）：事务回滚，不发事件
    sqlx::query("UPDATE listings SET stock = 0")
        .execute(&env.pool)
        .await
        .unwrap();
    let r = buy(&env, &b, "buy2", &a_island).await;
    assert_eq!(r.body["code"], "SOLD_OUT", "{}", r.body);
    assert!(
        next_event(&mut body, &mut buf, Duration::from_millis(300))
            .await
            .is_none()
    );

    drop(body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn scenery_persists_and_replays() {
    check_scenery(
        &[
            "lighthouse",
            "boathouse",
            "fishstall",
            "fishcrate",
            "lifebuoy",
        ],
        3,
    )
    .await;
    check_scenery(
        &[
            "windmill",
            "barn",
            "greenhouse",
            "clocktower",
            "well",
            "gazebo",
            "bench",
            "lamp",
            "planter",
        ],
        4,
    )
    .await;
    check_scenery(
        &[
            "studio",
            "fountain",
            "fruitstall",
            "desk",
            "mailbox",
            "maple",
            "signpost",
            "mushrooms",
        ],
        3,
    )
    .await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn launchpad_costs_30_and_is_one_per_island() {
    let env = setup().await;
    let owner = join(&env, "火箭迷").await;
    let id = settle(&env, &owner, "settle").await.body["islandId"].clone();
    let view = island(&env, &owner, &id).await;
    assert_eq!(view["prices"]["launchpad"], 30);
    let reply = apply(
        &env,
        &owner,
        "pad-1",
        &id,
        view["version"].as_i64().unwrap(),
        json!([{"type":"build","kind":"launchpad","x":6,"y":9}]),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let view = island(&env, &owner, &id).await;
    assert_eq!(view["buildings"][0]["kind"], "launchpad");
    assert_eq!(me(&env, &owner).await["member"]["balance"], 70);
    // 每岛限一座。
    let again = apply(
        &env,
        &owner,
        "pad-2",
        &id,
        view["version"].as_i64().unwrap(),
        json!([{"type":"build","kind":"launchpad","x":7,"y":9}]),
    )
    .await;
    assert_ne!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(
        island(&env, &owner, &id).await["buildings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    cleanup(env).await;
}

async fn check_scenery(kinds: &[&str], landmarks: usize) {
    let env = setup().await;
    let owner = join(&env, "园丁").await;
    let id = settle(&env, &owner, "settle").await.body["islandId"].clone();
    let mut view = island(&env, &owner, &id).await;
    for (row, group) in kinds.chunks(5).enumerate() {
        let actions: Vec<_> = group
            .iter()
            .enumerate()
            .map(|(i, kind)| json!({"type":"build","kind":kind,"x":6+i,"y":9+row}))
            .collect();
        let reply = apply(
            &env,
            &owner,
            &format!("garden-{row}"),
            &id,
            view["version"].as_i64().unwrap(),
            json!(actions),
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        view = island(&env, &owner, &id).await;
    }
    assert_eq!(view["buildings"].as_array().unwrap().len(), kinds.len());
    for (i, kind) in kinds.iter().enumerate() {
        assert_eq!(view["buildings"][i]["kind"], *kind);
        assert_eq!(view["prices"][*kind], if i < landmarks { 10 } else { 5 });
    }
    assert_eq!(
        me(&env, &owner).await["member"]["balance"],
        100 - 5 * (kinds.len() + landmarks)
    );
    assert!(view["shop"].is_null());
    let seq = seq_of(&env, &owner, &id, |p| p["kind"] == *kinds.last().unwrap()).await;
    let snapshot = at_seq(&env, &owner, &id, seq).await;
    assert_eq!(snapshot.body["buildings"], view["buildings"]);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn economy_offline_sale_and_replay() {
    let env = setup().await;
    let (a, id) = open_shop(&env, "经营者").await;
    let (b, _) = settled(&env, "访客").await;
    let sync = json!({"type":"economy","islandId":id});
    assert_eq!(
        cmd(&env, &b, "denied", sync.clone()).await.status,
        StatusCode::FORBIDDEN
    );
    sqlx::query("UPDATE islands SET economy_at=now()-interval '245 seconds'")
        .execute(&env.pool)
        .await
        .unwrap();
    let (one, two) = tokio::join!(
        cmd(&env, &a, "tick1", sync.clone()),
        cmd(&env, &a, "tick2", sync.clone())
    );
    let (first, next) = if one.body["rounds"] == 2 {
        (one, two)
    } else {
        (two, one)
    };
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["report"]["shop"], 2);
    assert_eq!(first.body["balance"], 50);
    assert_eq!(next.body["rounds"], 0);
    assert_eq!(next.body["warehouse"]["goods"]["fruit"], 2);
    assert_eq!(
        count(&env, "SELECT count(*) FROM ledger WHERE reason='npc'").await,
        1
    );
    let seq = first.body["version"].as_i64().unwrap();
    let snapshot = at_seq(&env, &a, &id, seq).await;
    assert_eq!(snapshot.body["shop"]["listing"]["stock"], 3);
    let sale = json!({"type":"economy","islandId":id,"sale":{"resource":"fruit","quantity":2}});
    let sold = cmd(&env, &a, "sale", sale.clone()).await;
    assert_eq!(sold.body["balance"], 52);
    assert_eq!(sold.body["warehouse"]["goods"]["fruit"], 0);
    assert_eq!(cmd(&env, &a, "sale", sale.clone()).await.body, sold.body);
    assert_eq!(
        cmd(&env, &a, "oversell", sale).await.status,
        StatusCode::CONFLICT
    );
    sqlx::query("UPDATE islands SET economy_at=now()-interval '10 hours'")
        .execute(&env.pool)
        .await
        .unwrap();
    let capped = cmd(&env, &a, "offline", sync.clone()).await;
    assert_eq!(capped.body["rounds"], 240);
    assert_eq!(capped.body["capped"], true);
    assert_eq!(capped.body["warehouse"]["goods"]["fruit"], 40);
    assert_eq!(capped.body["balance"], 67);
    assert_eq!(cmd(&env, &a, "again", sync).await.body["rounds"], 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn economy_uses_old_price_and_buildings_before_apply() {
    let env = setup().await;
    let (a, id) = open_shop(&env, "试营").await;
    let version = island(&env, &a, &id).await["version"].as_i64().unwrap();
    sqlx::query("UPDATE islands SET economy_at=now()-interval '245 seconds'")
        .execute(&env.pool)
        .await
        .unwrap();
    let r = apply(
        &env,
        &a,
        "edit",
        &id,
        version,
        json!([
            {"type":"set_price","price":20},
            {"type":"restock","stock":2},
            {"type":"build","kind":"greenhouse","x":9,"y":9}
        ]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["balance"], 38);
    let shop = island(&env, &a, &id).await;
    assert_eq!(shop["shop"]["listing"]["price"], 20);
    assert_eq!(shop["shop"]["listing"]["stock"], 5);
    let sync = cmd(&env, &a, "read", json!({"type":"economy","islandId":id})).await;
    assert_eq!(sync.body["warehouse"]["goods"]["fruit"], 2);
    assert!(sync.body["warehouse"]["goods"]["vegetables"].is_null());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn redesign_preserves_shop_history_and_daily_limits() {
    let env = setup().await;
    let (a, id) = open_shop(&env, "海风").await;
    let (b, _) = settled(&env, "访客").await;
    let initial = island(&env, &a, &id).await;
    let version = initial["version"].as_i64().unwrap();
    let edit = |seq: i64, change: Value| json!({"type":"redesign","islandId":id,"expectedVersion":seq,"edit":change});
    let rename = |kind: &str, name: &str| json!({"type":"rename","target":kind,"name":name});
    let first = edit(version, rename("town", "海风镇"));
    assert_eq!(
        cmd(&env, &b, "denied", first.clone()).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        cmd(&env, &a, "blank", edit(version, rename("town", " ")))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    let r = cmd(&env, &a, "first", first.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(cmd(&env, &a, "first", first).await.body, r.body);
    assert_eq!(
        cmd(&env, &a, "again", edit(version + 1, rename("town", "云镇")))
            .await
            .body["code"],
        "RENAME_LIMIT"
    );
    let changes = [
        rename("shop", "潮汐咖啡"),
        rename("product", "海盐拿铁"),
        json!({"type":"pave","tiles":[[7,9],[8,9]],"surface":"brick"}),
        json!({"type":"paint","x":8,"y":9,"tone":"mint"}),
        json!({"type":"move","x":8,"y":9,"to":[9,9]}),
        json!({"type":"remove","x":7,"y":9}),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let r = cmd(
            &env,
            &a,
            &format!("edit{i}"),
            edit(version + 1 + i as i64, change),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    }
    let seq = version + 7;
    for change in [
        json!({"type":"remove","x":9,"y":9}),
        json!({"type":"move","x":9,"y":9,"to":[6,9]}),
        json!({"type":"pave","tiles":[[7,9],[0,0]],"surface":"stone"}),
    ] {
        assert_eq!(
            cmd(&env, &a, "invalid", edit(seq, change)).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    let past = at_seq(&env, &a, &id, version).await.body;
    assert!(past["townName"].is_null());
    assert_eq!(past["shop"]["listing"]["name"], "橘猫拿铁");
    assert_eq!(past["shop"]["x"], 8);
    let live = island(&env, &b, &id).await;
    let replay = at_seq(&env, &a, &id, seq).await.body;
    for key in ["paving", "tones", "townName", "buildings"] {
        assert_eq!(live[key], replay[key])
    }
    assert_eq!(live["townName"], "海风镇");
    assert_eq!(live["tones"]["9,9"], "mint");
    assert_eq!(live["paving"]["7,9"], "brick");
    assert_eq!(live["shop"]["name"], "潮汐咖啡");
    assert_eq!(live["shop"]["listing"]["name"], "海盐拿铁");
    assert_eq!(live["shop"]["listing"]["stock"], 5);
    assert_eq!(live["shop"]["listingId"], initial["shop"]["listingId"]);
    let old = json!({"type":"buy","listingId":initial["shop"]["listingId"],"expectedListingVersion":initial["shop"]["listingVersion"],"expectedPrice":5});
    assert_eq!(cmd(&env, &b, "old", old).await.body["code"], "NAME_CHANGED");
    for target in ["product", "shop"] {
        assert_eq!(
            cmd(&env, &a, "limit", edit(seq, rename(target, "再改一次")))
                .await
                .body["code"],
            "RENAME_LIMIT"
        );
    }
    sqlx::query("UPDATE worlds SET epoch=epoch-interval '1 day'")
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        cmd(&env, &a, "tomorrow", edit(seq, rename("town", "云镇")))
            .await
            .status,
        StatusCode::OK
    );
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn river_changes_are_atomic_buildable_and_replayable() {
    let env = setup().await;
    let (a, id) = open_shop(&env, "溪岸").await;
    let before = island(&env, &a, &id).await;
    let seq = before["version"].as_i64().unwrap();
    let x = before["terrain"][9].as_str().unwrap().find('=').unwrap();
    let river = |tiles: Value| json!({"type":"redesign","islandId":id,"expectedVersion":seq,"edit":{"type":"river","tiles":tiles}});
    for invalid in [
        json!([[9, 9], [8, 9]]),
        json!([[9, 9], [0, 0]]),
        json!([[9, 9], [9, 9]]),
    ] {
        assert_eq!(
            cmd(&env, &a, "invalid", river(invalid)).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    let change = river(json!([[9, 9], [x, 9]]));
    let r = cmd(&env, &a, "river", change.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(cmd(&env, &a, "river", change).await.body, r.body);
    let after = island(&env, &a, &id).await;
    let row = after["terrain"][9].as_str().unwrap().as_bytes();
    assert_eq!(row[9], b'=');
    assert_eq!(row[x], b'.');
    assert_eq!(
        at_seq(&env, &a, &id, seq).await.body["terrain"],
        before["terrain"]
    );
    assert_eq!(
        at_seq(&env, &a, &id, seq + 1).await.body["terrain"],
        after["terrain"]
    );
    let tree = |col: usize| json!([{"type":"build","kind":"tree","x":col,"y":9}]);
    assert_eq!(
        apply(&env, &a, "water", &id, seq + 1, tree(9)).await.body["code"],
        "NOT_BUILDABLE"
    );
    assert_eq!(
        apply(&env, &a, "land", &id, seq + 1, tree(x)).await.status,
        StatusCode::OK
    );
    cleanup(env).await;
}
