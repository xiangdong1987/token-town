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
    sqlx::query("UPDATE worlds SET epoch = epoch - interval '1 day'")
        .execute(&env.pool)
        .await
        .unwrap();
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

    // 调价 8：价格变、余额不变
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
