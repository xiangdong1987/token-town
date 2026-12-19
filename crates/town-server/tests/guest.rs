//! 游客（未登录）只读浏览：岛屿列表、单个岛屿（现在的样子）、镇志公开；
//! 其余接口（岛史、签名簿、预览、命令、背包等）仍要登录。
//!
//! 需要 PostgreSQL，见 m1.rs 顶部说明。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::Value;

async fn guest_get(env: &Env, uri: &str) -> Reply {
    call(&env.app, Method::GET, uri, None, None, None).await
}

/// 入驻并建一家有货的小店，返回 (cookie, 岛 id)。
async fn shopkeeper(env: &Env, nickname: &str) -> (String, Value) {
    let cookie = join(env, nickname).await;
    let id = settle(env, &cookie, "settle").await.body["islandId"].clone();
    let v = island(env, &cookie, &id).await["version"].as_i64().unwrap();
    let r = apply(env, &cookie, "build", &id, v, sample_actions()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (cookie, id)
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn guests_browse_islands_shops_and_chronicle() {
    let env = setup().await;
    let (_alice, alice_island) = shopkeeper(&env, "alice").await;
    let bob = join(&env, "bob").await;
    let bob_island = settle(&env, &bob, "settle").await.body["islandId"].clone();

    // 岛屿列表：游客能看到所有岛，带建筑数和在售商品
    let r = guest_get(&env, "/api/v1/islands").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let islands = r.body["islands"].as_array().unwrap();
    assert_eq!(islands.len(), 2);
    let alice_row = islands.iter().find(|i| i["id"] == alice_island).unwrap();
    assert_eq!(alice_row["ownerNickname"], "alice");
    assert_eq!(alice_row["shopName"], "Fufu Coffee");
    assert_eq!(alice_row["buildings"], 3);
    assert_eq!(alice_row["listing"]["name"], "橘猫拿铁");
    assert_eq!(alice_row["listing"]["icon"], "coffee");
    assert_eq!(alice_row["listing"]["price"], 5);
    assert_eq!(alice_row["listing"]["stock"], 5);
    let bob_row = islands.iter().find(|i| i["id"] == bob_island).unwrap();
    assert_eq!(bob_row["buildings"], 0);
    assert!(bob_row["listing"].is_null());
    assert!(bob_row["shopName"].is_null());

    // 单个岛：游客看到现在的样子和小店，但不是岛主，也拿不到改名记录
    let r = guest_get(&env, &format!("/api/v1/islands/{alice_island}")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["isOwner"], false);
    assert_eq!(r.body["owner"]["nickname"], "alice");
    assert_eq!(r.body["shop"]["listing"]["name"], "橘猫拿铁");
    assert_eq!(r.body["renamed"], serde_json::json!({}));

    // 镇志公开
    let r = guest_get(&env, "/api/v1/chronicle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let items = r.body["items"].as_array().unwrap();
    assert!(
        items.iter().any(|i| i["islandId"] == alice_island),
        "{}",
        r.body
    );

    // 不存在的岛仍是 404
    let r = guest_get(&env, "/api/v1/islands/999999").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn guests_cannot_reach_private_or_write_endpoints() {
    let env = setup().await;
    let (_alice, id) = shopkeeper(&env, "alice").await;

    // 岛史回看、事件、签名簿、个人数据：要登录
    for uri in [
        format!("/api/v1/islands/{id}?atSeq=1"),
        format!("/api/v1/islands/{id}/events"),
        format!("/api/v1/islands/{id}/guestbook"),
        format!("/api/v1/islands/{id}/artifact"),
        "/api/v1/me".to_owned(),
        "/api/v1/me/summary".to_owned(),
        "/api/v1/inventory".to_owned(),
        "/api/v1/stream".to_owned(),
    ] {
        let r = guest_get(&env, &uri).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{uri}: {}", r.body);
    }

    // 写接口：要登录
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{id}/preview"),
        None,
        None,
        Some(serde_json::json!({"actions": []})),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        None,
        Some("k"),
        Some(serde_json::json!({"type": "settle"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn stale_session_browses_as_guest_but_bad_token_is_rejected() {
    let env = setup().await;
    let (alice, id) = shopkeeper(&env, "alice").await;

    // 登出后 cookie 失效：公开接口按游客处理，不报错
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/logout",
        Some(&alice),
        None,
        None,
    )
    .await;
    assert!(r.status.is_success(), "{}", r.body);
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/islands",
        Some(&alice),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{id}"),
        Some(&alice),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["isOwner"], false);
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/me",
        Some(&alice),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    // 带了 Authorization 头就必须是有效的 AI 凭据，不会退回游客
    let r = call_auth(
        &env.app,
        Method::GET,
        "/api/v1/islands",
        "Bearer nope",
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);
    assert_eq!(r.body["code"], "AGENT_TOKEN_INVALID", "{}", r.body);

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn owner_still_sees_own_island_as_owner() {
    let env = setup().await;
    let (alice, id) = shopkeeper(&env, "alice").await;
    let body = island(&env, &alice, &id).await;
    assert_eq!(body["isOwner"], true);
    cleanup(env).await;
}
