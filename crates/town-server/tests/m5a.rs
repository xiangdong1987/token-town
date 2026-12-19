//! M5a 验收（服务端部分）：账号绑定表、运营一次性登录链接、登录方式查询。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};
use town_server::accounts;

async fn player_id(env: &Env, cookie: &str) -> i64 {
    me(env, cookie).await["player"]["id"].as_i64().unwrap()
}

async fn redeem_link(env: &Env, token: &str) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/login-links/redeem",
        None,
        None,
        Some(json!({ "token": token })),
    )
    .await
}

fn assert_err(r: &Reply, status: StatusCode, code: &str) {
    assert_eq!(r.status, status, "{}", r.body);
    assert_eq!(r.body["code"], code, "{}", r.body);
}

async fn identities(env: &Env) -> Vec<(i64, String, String, String)> {
    sqlx::query_as(
        "SELECT player_id, provider, subject, login FROM external_identities ORDER BY player_id",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn providers_report_github_disabled_and_me_has_no_github() {
    let env = setup().await;
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/auth/providers",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body, json!({ "github": false }));

    let cookie = join(&env, "阿木").await;
    assert_eq!(me(&env, &cookie).await["github"], Value::Null);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn login_link_signs_in_once() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let id = player_id(&env, &cookie).await;

    let token = accounts::create_login_link(&env.pool, id)
        .await
        .unwrap()
        .expect("玩家存在");
    assert_eq!(token.len(), 64);
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    // 库里只存摘要。
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM login_links")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_ne!(stored, token.as_bytes());

    let r = redeem_link(&env, &token).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["player"]["id"], id);
    let new_cookie = r.cookie.expect("set-cookie");
    assert_ne!(new_cookie, cookie);
    let body = me(&env, &new_cookie).await;
    assert_eq!(body["player"]["id"], id);
    assert_eq!(body["player"]["nickname"], "阿木");

    // 用过一次即作废。
    let again = redeem_link(&env, &token).await;
    assert_err(&again, StatusCode::UNAUTHORIZED, "LOGIN_LINK_INVALID");
    assert!(again.cookie.is_none());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn expired_or_forged_login_links_are_rejected_alike() {
    let env = setup().await;
    let cookie = join(&env, "阿木").await;
    let id = player_id(&env, &cookie).await;

    let token = accounts::create_login_link(&env.pool, id)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE login_links SET expires_at = now() - interval '1 second'")
        .execute(&env.pool)
        .await
        .unwrap();
    let r = redeem_link(&env, &token).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "LOGIN_LINK_INVALID");
    assert!(r.cookie.is_none());

    let forged = "ab".repeat(32);
    assert_err(
        &redeem_link(&env, &forged).await,
        StatusCode::UNAUTHORIZED,
        "LOGIN_LINK_INVALID",
    );
    assert_err(
        &redeem_link(&env, "").await,
        StatusCode::UNAUTHORIZED,
        "LOGIN_LINK_INVALID",
    );
    // 不存在的玩家不生成链接。
    assert!(
        accounts::create_login_link(&env.pool, id + 1000)
            .await
            .unwrap()
            .is_none()
    );
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn bind_conflicts_change_nothing() {
    let env = setup().await;
    let a = join(&env, "阿木").await;
    let b = join(&env, "小鱼").await;
    let a_id = player_id(&env, &a).await;
    let b_id = player_id(&env, &b).await;

    let mut tx = env.pool.begin().await.unwrap();
    accounts::bind(&mut tx, a_id, "github", "1001", "amu")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        accounts::find_player(&env.pool, "github", "1001")
            .await
            .unwrap(),
        Some(a_id)
    );
    assert_eq!(
        accounts::find_player(&env.pool, "github", "2002")
            .await
            .unwrap(),
        None
    );
    assert_eq!(me(&env, &a).await["github"], json!({ "login": "amu" }));
    let before = identities(&env).await;

    // 这个 GitHub 已经绑了别人。
    let mut tx = env.pool.begin().await.unwrap();
    let e = accounts::bind(&mut tx, b_id, "github", "1001", "amu")
        .await
        .unwrap_err();
    assert_eq!(e.status, StatusCode::CONFLICT);
    assert_eq!(e.code, "GITHUB_ALREADY_BOUND");
    tx.rollback().await.unwrap();

    // 这位玩家已经绑了别的 GitHub。
    let mut tx = env.pool.begin().await.unwrap();
    let e = accounts::bind(&mut tx, a_id, "github", "2002", "other")
        .await
        .unwrap_err();
    assert_eq!(e.status, StatusCode::CONFLICT);
    assert_eq!(e.code, "PLAYER_ALREADY_BOUND");
    tx.rollback().await.unwrap();

    assert_eq!(identities(&env).await, before);
    assert_eq!(me(&env, &b).await["github"], Value::Null);
    cleanup(env).await;
}
