//! M5b 发奖在游戏里的提示：领奖人下次上线的离线摘要列出「贡献 PR #编号 获得奖励」，
//! 关闭摘要时随已读一起回传 `awardCursor`。只给领奖人本人看，不进岛史、镇志，访客看不到。
//! 需要 PostgreSQL 的用例带 `#[ignore]`，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};
use sqlx::PgPool;
use town_server::admin::{Role, create_admin};
use town_server::award::{PullRequest, award};

const OPERATOR: &str = "ops";

fn pr(number: u64, author_id: i64) -> PullRequest {
    PullRequest {
        repo: "owner/repo".to_owned(),
        number,
        title: "新装饰".to_owned(),
        merged: true,
        author_id,
        author_login: format!("u{author_id}"),
    }
}

async fn world_id(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT id FROM worlds WHERE name = 'default'")
        .fetch_one(pool)
        .await
        .unwrap()
}

struct Member {
    cookie: String,
    island: Value,
}

/// 入驻并绑定 GitHub 账号（编号 `github_id`）。
async fn member(env: &Env, nickname: &str, github_id: i64) -> Member {
    let cookie = join(env, nickname).await;
    let r = settle(env, &cookie, "settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let me = me(env, &cookie).await;
    let id = me["player"]["id"].as_i64().unwrap();
    sqlx::query(
        "INSERT INTO external_identities (player_id, provider, subject, login) VALUES ($1, 'github', $2, $3)",
    )
    .bind(id)
    .bind(github_id.to_string())
    .bind(format!("u{github_id}"))
    .execute(&env.pool)
    .await
    .unwrap();
    Member {
        cookie,
        island: me["member"]["islandId"].clone(),
    }
}

async fn ready() -> (Env, i64, Member) {
    let env = setup().await;
    create_admin(&env.pool, OPERATOR, Role::Operator)
        .await
        .unwrap();
    let wid = world_id(&env.pool).await;
    let amu = member(&env, "阿木", 4242).await;
    (env, wid, amu)
}

/// 发奖并返回这笔奖励的账本编号。
async fn give(env: &Env, wid: i64, number: u64, github_id: i64, amount: i64) -> i64 {
    award(
        &env.pool,
        wid,
        &pr(number, github_id),
        amount,
        OPERATOR,
        None,
    )
    .await
    .unwrap();
    sqlx::query_scalar("SELECT max(id) FROM ledger WHERE reason = 'pr_award'")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn summary(env: &Env, cookie: &str) -> Value {
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/me/summary",
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

/// 新网页关闭摘要：读到的岛史序号与发奖游标一起回传。
async fn read(env: &Env, m: &Member, seq: i64, award_cursor: Option<i64>) -> Reply {
    let mut body = json!({ "seq": seq });
    if let Some(c) = award_cursor {
        body["awardCursor"] = json!(c);
    }
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{}/read", m.island),
        Some(&m.cookie),
        None,
        Some(body),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r
}

fn award_json(ledger_id: i64, pr: u64, amount: i64) -> Value {
    json!({ "ledgerId": ledger_id, "pr": pr, "amount": amount })
}

async fn island_version(env: &Env, m: &Member) -> i64 {
    island(env, &m.cookie, &m.island).await["version"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn award_shows_once_in_own_summary() {
    let (env, wid, amu) = ready().await;
    let bob = member(&env, "Bob", 5151).await;

    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([]), "{s}");
    assert_eq!(s["awardCursor"], 0, "{s}");

    let version = island_version(&env, &amu).await;
    let l1 = give(&env, wid, 7, 4242, 50).await;
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([award_json(l1, 7, 50)]), "{s}");
    assert_eq!(s["awardCursor"], l1);
    // 摘要只读：再取一次不变
    assert_eq!(summary(&env, &amu.cookie).await, s);
    // 发奖不写岛史：岛的版本不变，也就不会进镇志与访客看到的岛史
    assert_eq!(island_version(&env, &amu).await, version);
    // 别的玩家看不到
    let other = summary(&env, &bob.cookie).await;
    assert_eq!(other["awards"], json!([]), "{other}");
    assert_eq!(other["awardCursor"], 0);

    // 关闭摘要：带上游标 → 这笔奖励不再出现
    let r = read(&env, &amu, version, Some(l1)).await;
    assert_eq!(r.body["awardCursor"], l1, "{}", r.body);
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([]), "{s}");
    assert_eq!(s["awardCursor"], l1);

    // 再发一笔：只出现新的这一笔
    let l2 = give(&env, wid, 8, 4242, 30).await;
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([award_json(l2, 8, 30)]), "{s}");
    assert_eq!(s["awardCursor"], l2);

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn award_between_summary_and_read_is_not_lost() {
    let (env, wid, amu) = ready().await;
    let l1 = give(&env, wid, 7, 4242, 50).await;
    let shown = summary(&env, &amu.cookie).await;
    assert_eq!(shown["awardCursor"], l1);

    // 摘要显示之后、玩家关闭之前又发了一笔
    let l2 = give(&env, wid, 8, 4242, 20).await;
    let seq = shown["currentSeq"].as_i64().unwrap();
    read(&env, &amu, seq, Some(l1)).await;
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([award_json(l2, 8, 20)]), "{s}");

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn forged_award_cursor_cannot_hide_later_awards() {
    let (env, wid, amu) = ready().await;
    let bob = member(&env, "Bob", 5151).await;

    // 还没有任何奖励时乱写游标：游标停在 0
    let r = read(&env, &amu, 0, Some(i64::MAX)).await;
    assert_eq!(r.body["awardCursor"], 0, "{}", r.body);
    let l1 = give(&env, wid, 7, 4242, 50).await;
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([award_json(l1, 7, 50)]), "{s}");

    // 有奖励后乱写：最多记到自己最新的一笔
    let r = read(&env, &amu, 0, Some(l1 + 1_000_000)).await;
    assert_eq!(r.body["awardCursor"], l1, "{}", r.body);
    // 拿别人更新的一笔账本编号来写也一样
    let lb = give(&env, wid, 9, 5151, 10).await;
    assert!(lb > l1);
    let r = read(&env, &amu, 0, Some(lb)).await;
    assert_eq!(r.body["awardCursor"], l1, "{}", r.body);
    let l2 = give(&env, wid, 10, 4242, 40).await;
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([award_json(l2, 10, 40)]), "{s}");
    // Bob 只看到自己的那一笔
    let s = summary(&env, &bob.cookie).await;
    assert_eq!(s["awards"], json!([award_json(lb, 9, 10)]), "{s}");

    // 负数、更小的游标不回退
    let r = read(&env, &amu, 0, Some(-5)).await;
    assert_eq!(r.body["awardCursor"], l1, "{}", r.body);

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn visitor_read_moves_only_own_award_cursor() {
    let (env, wid, amu) = ready().await;
    let bob = member(&env, "Bob", 5151).await;
    let l1 = give(&env, wid, 7, 4242, 50).await;

    // Bob 在阿木的岛上标记已读，带上阿木那笔奖励的账本编号：Bob 自己还没有奖励，位置停在 0
    let visit = Member {
        cookie: bob.cookie.clone(),
        island: amu.island.clone(),
    };
    let r = read(&env, &visit, 0, Some(l1)).await;
    assert_eq!(r.body["awardCursor"], 0, "{}", r.body);
    // Bob 有了自己的奖励后，在阿木的岛上回传它：记下的是 Bob 自己的位置
    let lb = give(&env, wid, 8, 5151, 10).await;
    let r = read(&env, &visit, 0, Some(lb)).await;
    assert_eq!(r.body["awardCursor"], lb, "{}", r.body);
    // 只动了 Bob 自己的位置：Bob 的奖励看过了，阿木的仍然显示
    assert_eq!(summary(&env, &bob.cookie).await["awards"], json!([]));
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([award_json(l1, 7, 50)]), "{s}");

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn old_client_read_keeps_awards_showing() {
    let (env, wid, amu) = ready().await;
    let l1 = give(&env, wid, 7, 4242, 50).await;
    let s = summary(&env, &amu.cookie).await;
    let seq = s["currentSeq"].as_i64().unwrap();
    // 旧网页只回传岛史序号
    let r = read(&env, &amu, seq, None).await;
    assert_eq!(r.body["lastSeq"], seq);
    assert_eq!(r.body["awardCursor"], 0, "{}", r.body);
    let s = summary(&env, &amu.cookie).await;
    assert_eq!(s["awards"], json!([award_json(l1, 7, 50)]), "{s}");
    assert_eq!(s["lastReadSeq"], seq);

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn awards_are_oldest_first_and_capped_at_20() {
    let (env, wid, amu) = ready().await;
    let mut ids = Vec::new();
    for n in 1..=25u64 {
        ids.push(give(&env, wid, n, 4242, n as i64).await);
    }
    let s = summary(&env, &amu.cookie).await;
    let expect: Vec<Value> = (1..=20u64)
        .map(|n| award_json(ids[n as usize - 1], n, n as i64))
        .collect();
    assert_eq!(s["awards"], json!(expect), "{s}");
    assert_eq!(s["awardCursor"], ids[19]);

    read(&env, &amu, 0, Some(ids[19])).await;
    let s = summary(&env, &amu.cookie).await;
    let expect: Vec<Value> = (21..=25u64)
        .map(|n| award_json(ids[n as usize - 1], n, n as i64))
        .collect();
    assert_eq!(s["awards"], json!(expect), "{s}");
    assert_eq!(s["awardCursor"], ids[24]);

    cleanup(env).await;
}
