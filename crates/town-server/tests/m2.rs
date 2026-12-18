//! M2 验收（服务端部分）：T05 每日委托、补货与调价。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};

async fn claim(env: &Env, cookie: &str, key: &str) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(json!({"type": "claim_daily"})),
    )
    .await
}

async fn set_balance(env: &Env, cookie: &str, balance: i32) {
    let id = me(env, cookie).await["player"]["id"].as_i64().unwrap();
    sqlx::query("UPDATE memberships SET balance = $1 WHERE player_id = $2")
        .bind(balance)
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();
}

async fn balance(env: &Env, cookie: &str) -> i64 {
    me(env, cookie).await["member"]["balance"].as_i64().unwrap()
}

async fn daily_rows(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ledger WHERE reason = 'daily'")
        .fetch_one(&env.pool)
        .await
        .unwrap()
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

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t05_daily_claim() {
    let env = setup().await;
    let alice = join(&env, "Roberto").await;
    let bob = join(&env, "Alice").await;
    let carol = join(&env, "Carol").await;
    for (i, c) in [&alice, &bob, &carol].into_iter().enumerate() {
        settle(&env, c, &format!("settle-{i}")).await;
    }

    // 余额 9：可领，领后 14
    set_balance(&env, &alice, 9).await;
    assert_eq!(me(&env, &alice).await["member"]["dailyClaimable"], true);
    let r = claim(&env, &alice, "c1").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["balance"], 14);
    assert_eq!(balance(&env, &alice).await, 14);
    // 同键重放返回原结果
    assert_eq!(claim(&env, &alice, "c1").await.body, r.body);
    assert_eq!(daily_rows(&env).await, 1);

    // 当天再领：余额降到 9 后仍被拒
    set_balance(&env, &alice, 9).await;
    assert_eq!(me(&env, &alice).await["member"]["dailyClaimable"], false);
    let r = claim(&env, &alice, "c2").await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.body["code"], "DAILY_ALREADY_CLAIMED");

    // 余额 10：不够资格
    set_balance(&env, &bob, 10).await;
    assert_eq!(me(&env, &bob).await["member"]["dailyClaimable"], false);
    let r = claim(&env, &bob, "c1").await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.body["code"], "DAILY_NOT_ELIGIBLE");
    assert_eq!(balance(&env, &bob).await, 10);

    // 6 个并发（不同幂等键）只成功一次
    set_balance(&env, &carol, 9).await;
    let results = futures::future::join_all((0..6).map(|i| {
        let env = &env;
        let carol = carol.clone();
        async move { claim(env, &carol, &format!("race-{i}")).await.status }
    }))
    .await;
    let ok = results.iter().filter(|s| **s == StatusCode::OK).count();
    assert_eq!(ok, 1, "{results:?}");
    assert!(
        results
            .iter()
            .all(|s| *s == StatusCode::OK || *s == StatusCode::UNPROCESSABLE_ENTITY),
        "{results:?}"
    );
    assert_eq!(balance(&env, &carol).await, 14);
    assert_eq!(daily_rows(&env).await, 2); // alice 一次 + carol 一次

    // 世界日往后一天：同一成员余额 9 可再领
    sqlx::query("UPDATE worlds SET epoch = epoch - interval '1 day'")
        .execute(&env.pool)
        .await
        .unwrap();
    set_balance(&env, &alice, 9).await;
    assert_eq!(me(&env, &alice).await["member"]["dailyClaimable"], true);
    let r = claim(&env, &alice, "c3").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["balance"], 14);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn restock_and_set_price() {
    let env = setup().await;
    let (alice, id) = open_shop(&env, "Roberto").await;
    let bob = join(&env, "Alice").await;
    settle(&env, &bob, "settle").await;

    let view = island(&env, &alice, &id).await;
    assert_eq!(balance(&env, &alice).await, 40);
    assert_eq!(view["shop"]["listing"]["stock"], 5);
    let listing_id = view["shop"]["listingId"].as_i64().unwrap();
    assert_eq!(view["shop"]["listingVersion"], 0);
    let v = view["version"].as_i64().unwrap();

    // 补货 5：余额 35、库存 10、商品版本 +1
    let r = apply(
        &env,
        &alice,
        "r1",
        &id,
        v,
        json!([{"type":"restock","stock":5}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["balance"], 35);
    let view = island(&env, &alice, &id).await;
    assert_eq!(view["shop"]["listing"]["stock"], 10);
    assert_eq!(view["shop"]["listingId"], listing_id);
    assert_eq!(view["shop"]["listingVersion"], 1);
    let v = view["version"].as_i64().unwrap();

    // 调价 8：价格变、余额不变，且不写 delta 为 0 的账本行
    let ledger_before: i64 = sqlx::query_scalar("SELECT count(*) FROM ledger")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let r = apply(
        &env,
        &alice,
        "p1",
        &id,
        v,
        json!([{"type":"set_price","price":8}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["balance"], 35);
    let ledger_after: i64 = sqlx::query_scalar("SELECT count(*) FROM ledger")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ledger_after, ledger_before, "set_price 不应写账本行");
    let view = island(&env, &alice, &id).await;
    assert_eq!(view["shop"]["listing"]["price"], 8);
    assert_eq!(view["shop"]["listingVersion"], 2);
    let v = view["version"].as_i64().unwrap();

    // 库存补到 18，再补 3 超上限：422 且无变化
    let r = apply(
        &env,
        &alice,
        "r2",
        &id,
        v,
        json!([{"type":"restock","stock":8}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let before = island(&env, &alice, &id).await;
    assert_eq!(before["shop"]["listing"]["stock"], 18);
    let bal = balance(&env, &alice).await;
    let v = before["version"].as_i64().unwrap();
    let r = apply(
        &env,
        &alice,
        "r3",
        &id,
        v,
        json!([{"type":"restock","stock":3}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.body["code"], "STOCK_CAP_EXCEEDED");
    assert_eq!(island(&env, &alice, &id).await, before);
    assert_eq!(balance(&env, &alice).await, bal);

    // 访客不能补货
    let r = apply(
        &env,
        &bob,
        "x1",
        &id,
        v,
        json!([{"type":"restock","stock":1}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["code"], "NOT_OWNER");
    cleanup(env).await;
}

async fn buy(
    env: &Env,
    cookie: &str,
    key: &str,
    listing_id: i64,
    version: i64,
    price: i64,
) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(json!({
            "type": "buy",
            "listingId": listing_id,
            "expectedListingVersion": version,
            "expectedPrice": price,
        })),
    )
    .await
}

async fn inventory(env: &Env, cookie: &str) -> Value {
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/inventory",
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

async fn events(env: &Env, cookie: &str, id: &Value) -> Vec<Value> {
    let r = call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{id}/events"),
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["events"].as_array().unwrap().clone()
}

async fn db_balance(env: &Env, nickname: &str) -> i64 {
    sqlx::query_scalar::<_, i32>(
        "SELECT m.balance FROM memberships m JOIN players p ON p.id = m.player_id WHERE p.nickname = $1",
    )
    .bind(nickname)
    .fetch_one(&env.pool)
    .await
    .unwrap() as i64
}

async fn ledger_sum(env: &Env, nicknames: &[&str]) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(sum(l.delta), 0)::BIGINT FROM ledger l JOIN players p ON p.id = l.player_id
         WHERE p.nickname = ANY($1)",
    )
    .bind(nicknames.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn count(env: &Env, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

/// 另一个世界里的一件商品（直接写库），返回商品编号。
async fn foreign_listing(env: &Env) -> i64 {
    let mut tx = env.pool.begin().await.unwrap();
    let world: i64 = sqlx::query_scalar(
        "INSERT INTO worlds (name, map_seed) VALUES ('elsewhere', 7) RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let player: i64 =
        sqlx::query_scalar("INSERT INTO players (nickname) VALUES ('Stranger') RETURNING id")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    sqlx::query("INSERT INTO memberships (world_id, player_id, balance) VALUES ($1, $2, 100)")
        .bind(world)
        .bind(player)
        .execute(&mut *tx)
        .await
        .unwrap();
    let island: i64 = sqlx::query_scalar(
        "INSERT INTO islands (world_id, owner_id, seed, terrain_v1)
         SELECT $1, $2, seed, terrain_v1 FROM islands ORDER BY id LIMIT 1 RETURNING id",
    )
    .bind(world)
    .bind(player)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let shop: i64 = sqlx::query_scalar(
        "INSERT INTO buildings (island_id, x, y, kind, name, creator_id) VALUES ($1, 8, 9, 'shop', 'Far Tea', $2) RETURNING id",
    )
    .bind(island)
    .bind(player)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let listing: i64 = sqlx::query_scalar(
        "INSERT INTO listings (shop_id, name, description, icon, price, stock) VALUES ($1, '远方的茶', '', 'tea', 5, 5) RETURNING id",
    )
    .bind(shop)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    listing
}

type Snapshot = (i64, i64, Value, i64, i64, i64, i64);

/// 卖家余额、买家余额、卖家岛视图，以及购买、账本、事件、命令的行数。
async fn snapshot(env: &Env, viewer: &str, island_id: &Value) -> Snapshot {
    (
        db_balance(env, "Roberto").await,
        db_balance(env, "Alice").await,
        island(env, viewer, island_id).await,
        count(env, "SELECT count(*) FROM purchases").await,
        count(env, "SELECT count(*) FROM ledger").await,
        count(env, "SELECT count(*) FROM events").await,
        count(env, "SELECT count(*) FROM commands").await,
    )
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t03_first_sale() {
    let env = setup().await;
    let (alice, a_id) = open_shop(&env, "Roberto").await;
    let bob = join(&env, "Alice").await;
    let b_id = settle(&env, &bob, "settle").await.body["islandId"].clone();
    assert_eq!(balance(&env, &alice).await, 40);

    let view = island(&env, &bob, &a_id).await;
    let listing_id = view["shop"]["listingId"].as_i64().unwrap();
    let lv = view["shop"]["listingVersion"].as_i64().unwrap();
    assert_eq!(view["shop"]["listing"]["stock"], 5);

    // 自己买自己：失败且无变化
    let r = buy(&env, &alice, "self", listing_id, lv, 5).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r.body);
    assert_eq!(r.body["code"], "CANNOT_BUY_OWN");

    // 跨世界、不存在的商品：404
    let foreign = foreign_listing(&env).await;
    let r = buy(&env, &bob, "far", foreign, 0, 5).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
    assert_eq!(r.body["code"], "LISTING_NOT_FOUND");
    let r = buy(&env, &bob, "none", 999_999, 0, 5).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
    assert_eq!(r.body["code"], "LISTING_NOT_FOUND");

    // A 退出不再操作（离线），B 照常成交
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/logout",
        Some(&alice),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    let r = buy(&env, &bob, "b1", listing_id, lv, 5).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["balance"], 95);
    assert_eq!(r.body["stock"], 4);
    let purchase_id = r.body["purchaseId"].as_i64().unwrap();

    assert_eq!(db_balance(&env, "Roberto").await, 45);
    assert_eq!(balance(&env, &bob).await, 95);
    let view = island(&env, &bob, &a_id).await;
    assert_eq!(view["shop"]["listing"]["stock"], 4);
    assert_eq!(view["shop"]["listingVersion"], lv + 1);

    let inv = inventory(&env, &bob).await;
    let items = inv["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{inv}");
    let item = &items[0];
    assert_eq!(item["purchaseId"], purchase_id);
    assert_eq!(item["shopName"], "Fufu Coffee");
    assert_eq!(item["productName"], "橘猫拿铁");
    assert_eq!(item["icon"], "coffee");
    assert_eq!(item["price"], 5);
    assert_eq!(item["sellerNickname"], "Roberto");
    assert_eq!(item["sellerIslandId"], a_id);
    assert!(item["boughtAt"].is_string(), "{item}");

    // 快照不随后续改名改价变化
    sqlx::query("UPDATE listings SET name = '改名了', price = 9 WHERE id = $1")
        .bind(listing_id)
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(inventory(&env, &bob).await, inv);

    // 两岛岛史末尾：A 岛 sold，B 岛 bought，同一 purchase_id
    let a_events = events(&env, &bob, &a_id).await;
    let sold = &a_events.last().unwrap()["payload"];
    assert_eq!(sold["type"], "sold", "{sold}");
    assert_eq!(sold["purchase_id"], purchase_id);
    assert_eq!(sold["buyer"], "Alice");
    assert_eq!(sold["price"], 5);
    let b_events = events(&env, &bob, &b_id).await;
    let bought = &b_events.last().unwrap()["payload"];
    assert_eq!(bought["type"], "bought", "{bought}");
    assert_eq!(bought["purchase_id"], purchase_id);
    assert_eq!(bought["seller"], "Roberto");
    assert_eq!(bought["shop"], "Fufu Coffee");
    // 岛版本等于末尾序号
    assert_eq!(
        island(&env, &bob, &a_id).await["version"],
        a_events.last().unwrap()["seq"]
    );
    assert_eq!(
        island(&env, &bob, &b_id).await["version"],
        b_events.last().unwrap()["seq"]
    );

    // 账本：A+B 合计 140；purchase/sale 各一行
    assert_eq!(ledger_sum(&env, &["Roberto", "Alice"]).await, 140);
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger WHERE reason IN ('purchase', 'sale')"
        )
        .await,
        2
    );
    // 卖家的背包是空的
    let carol = join(&env, "Carol").await;
    assert_eq!(inventory(&env, &carol).await["items"], json!([]));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t04_contention_and_recovery() {
    let env = setup().await;
    let (alice, a_id) = open_shop(&env, "Roberto").await;
    let bob = join(&env, "Alice").await;
    settle(&env, &bob, "settle").await;
    let carol = join(&env, "Carol").await;
    settle(&env, &carol, "settle").await;
    let view = island(&env, &bob, &a_id).await;
    let listing_id = view["shop"]["listingId"].as_i64().unwrap();

    // 只剩最后一件：B、C 并发抢
    sqlx::query("UPDATE listings SET stock = 1 WHERE id = $1")
        .bind(listing_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (rb, rc) = tokio::join!(
        buy(&env, &bob, "last", listing_id, 0, 5),
        buy(&env, &carol, "last", listing_id, 0, 5),
    );
    let mut statuses = [(rb.status, rb.body.clone()), (rc.status, rc.body.clone())];
    statuses.sort_by_key(|(s, _)| s.as_u16());
    assert_eq!(statuses[0].0, StatusCode::OK, "{statuses:?}");
    assert_eq!(
        statuses[1].0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{statuses:?}"
    );
    assert_eq!(statuses[1].1["code"], "SOLD_OUT");
    assert_eq!(statuses[0].1["stock"], 0);
    assert_eq!(
        island(&env, &bob, &a_id).await["shop"]["listing"]["stock"],
        0
    );
    assert_eq!(count(&env, "SELECT count(*) FROM purchases").await, 1);
    assert_eq!(db_balance(&env, "Roberto").await, 45);
    assert_eq!(
        db_balance(&env, "Alice").await + db_balance(&env, "Carol").await,
        195
    );

    // 补货后 B 用同一幂等键重复提交（先并发，再顺序重放）：只扣一次
    let v = island(&env, &alice, &a_id).await["version"]
        .as_i64()
        .unwrap();
    let r = apply(
        &env,
        &alice,
        "r1",
        &a_id,
        v,
        json!([{"type":"restock","stock":5}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let b_before = db_balance(&env, "Alice").await;
    let inv_before = inventory(&env, &bob).await["items"]
        .as_array()
        .unwrap()
        .len();
    let (r1, r2) = tokio::join!(
        buy(&env, &bob, "dup", listing_id, 0, 5),
        buy(&env, &bob, "dup", listing_id, 0, 5),
    );
    assert_eq!(r1.status, StatusCode::OK, "{}", r1.body);
    assert_eq!(r2.status, StatusCode::OK, "{}", r2.body);
    assert_eq!(r1.body, r2.body);
    let r3 = buy(&env, &bob, "dup", listing_id, 0, 5).await;
    assert_eq!(r3.status, StatusCode::OK);
    assert_eq!(r3.body, r1.body);
    assert_eq!(db_balance(&env, "Alice").await, b_before - 5);
    assert_eq!(
        inventory(&env, &bob).await["items"]
            .as_array()
            .unwrap()
            .len(),
        inv_before + 1
    );
    assert_eq!(
        island(&env, &bob, &a_id).await["shop"]["listing"]["stock"],
        4
    );

    // 调价到 7 后用旧价 5 确认：PRICE_CHANGED，无变化
    let v = island(&env, &alice, &a_id).await["version"]
        .as_i64()
        .unwrap();
    let r = apply(
        &env,
        &alice,
        "p1",
        &a_id,
        v,
        json!([{"type":"set_price","price":7}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let before = snapshot(&env, &bob, &a_id).await;
    let lv = before.2["shop"]["listingVersion"].as_i64().unwrap();
    let r = buy(&env, &bob, "old-price", listing_id, lv, 5).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r.body);
    assert_eq!(r.body["code"], "PRICE_CHANGED");
    assert_eq!(snapshot(&env, &bob, &a_id).await, before);

    // 事务中途异常：写 bought 事件时失败 → 500，整笔回滚（NOT VALID：只拦新行）
    sqlx::query(
        "ALTER TABLE events ADD CONSTRAINT test_no_bought CHECK (type <> 'bought') NOT VALID",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let r = buy(&env, &bob, "boom", listing_id, lv, 7).await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.body);
    assert_eq!(snapshot(&env, &bob, &a_id).await, before);
    sqlx::query("ALTER TABLE events DROP CONSTRAINT test_no_bought")
        .execute(&env.pool)
        .await
        .unwrap();
    // 同一幂等键、同一内容重试：成功且只有一笔
    let r = buy(&env, &bob, "boom", listing_id, lv, 7).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["balance"], before.1 - 7);
    assert_eq!(r.body["stock"], 3);
    let again = buy(&env, &bob, "boom", listing_id, lv, 7).await;
    assert_eq!(again.body, r.body);
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM purchases p JOIN commands c ON c.id = p.command_id WHERE c.idempotency_key = 'boom'"
        )
        .await,
        1
    );
    assert_eq!(
        count(&env, "SELECT count(*) FROM purchases").await,
        before.3 + 1
    );
    assert_eq!(db_balance(&env, "Roberto").await, before.0 + 7);
    cleanup(env).await;
}
