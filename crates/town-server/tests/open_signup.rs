//! 用 GitHub 开放注册：开关、GitHub 账号年龄、每日名额、已入驻的直接登录。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use town_server::OpenSignup;

const OPEN: OpenSignup = OpenSignup {
    daily_limit: 20,
    min_github_days: 30,
};

fn query_param(url: &str, name: &str) -> Option<String> {
    url.split_once('?')?
        .1
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
        .map(str::to_owned)
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// 发起开放注册；发起时就被拒时返回 Err(跳转地址)。
async fn start(env: &Env, nickname: &str) -> Result<(String, String), String> {
    let nav = navigate(
        &env.app,
        &format!(
            "/auth/github/start?intent=signup&nickname={}",
            enc(nickname)
        ),
        &[],
    )
    .await;
    assert_eq!(nav.status, StatusCode::FOUND, "{:?}", nav.location);
    let loc = nav.location().to_owned();
    match query_param(&loc, "state") {
        Some(state) if loc.contains("/login/oauth/authorize") => {
            Ok((state, nav.cookie("town_oauth").expect("oauth cookie")))
        }
        _ => Err(loc),
    }
}

/// 完整走一遍：发起 → GitHub 授权 → 回调，返回回调的跳转。
async fn signup(env: &Env, gh: &FakeGithub, nickname: &str, code: &str, user: (i64, &str)) -> Nav {
    let (state, oc) = start(env, nickname).await.expect("发起应跳 GitHub");
    gh.grant(code, user.0, user.1);
    let nav = navigate(
        &env.app,
        &format!("/auth/github/callback?code={code}&state={state}"),
        &[oc.as_str()],
    )
    .await;
    assert_eq!(nav.status, StatusCode::FOUND, "{:?}", nav.location);
    nav
}

async fn count(env: &Env, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn rows(env: &Env) -> (i64, i64, i64) {
    (
        count(env, "players").await,
        count(env, "external_identities").await,
        count(env, "open_signups").await,
    )
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn signup_creates_player_and_counts_quota() {
    let gh = FakeGithub::start().await;
    let env = setup_signup(&gh, Some(OPEN)).await;
    let nav = signup(&env, &gh, "阿木", "c1", (5001, "amu")).await;
    let loc = nav.location();
    assert!(
        loc.starts_with("/island/") && loc.ends_with("?auth=github_join_ok"),
        "{loc}"
    );
    assert!(nav.cookie("town_session").is_some());
    assert_eq!(rows(&env).await, (1, 1, 1));

    // 已入驻的 GitHub 再走开放注册：直接登录，不新建、不占名额
    let nav = signup(&env, &gh, "别的名字", "c2", (5001, "amu")).await;
    assert!(
        nav.location().ends_with("?auth=github_login_ok"),
        "{:?}",
        nav.location
    );
    assert!(nav.cookie("town_session").is_some());
    assert_eq!(rows(&env).await, (1, 1, 1));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn signup_rejects_new_accounts_and_full_days() {
    let gh = FakeGithub::start().await;
    let env = setup_signup(
        &gh,
        Some(OpenSignup {
            daily_limit: 1,
            min_github_days: 30,
        }),
    )
    .await;
    // 注册 3 天的 GitHub 太新；没有 created_at 也按太新处理
    let three_days_ago: String = sqlx::query_scalar(
        "SELECT to_char((now() - interval '3 days') AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    gh.created_at("fresh", Some(&three_days_ago));
    let nav = signup(&env, &gh, "新号", "c1", (6001, "fresh")).await;
    assert_eq!(nav.location(), "/?auth=GITHUB_TOO_NEW");
    gh.created_at("nodate", None);
    let nav = signup(&env, &gh, "无日期", "c2", (6002, "nodate")).await;
    assert_eq!(nav.location(), "/?auth=GITHUB_TOO_NEW");
    gh.created_at("weird", Some("yesterday"));
    let nav = signup(&env, &gh, "怪日期", "c3", (6003, "weird")).await;
    assert_eq!(nav.location(), "/?auth=GITHUB_TOO_NEW");
    assert!(nav.cookie("town_session").is_none());
    let before = rows(&env).await;

    // 名额 1：第一个成功，第二个满
    let nav = signup(&env, &gh, "第一位", "c4", (6004, "first")).await;
    assert!(
        nav.location().ends_with("?auth=github_join_ok"),
        "{:?}",
        nav.location
    );
    let nav = signup(&env, &gh, "第二位", "c5", (6005, "second")).await;
    assert_eq!(nav.location(), "/?auth=SIGNUP_FULL");
    assert!(nav.cookie("town_session").is_none());
    assert_eq!(rows(&env).await, (before.0 + 1, before.1 + 1, before.2 + 1));

    // 邀请码入驻不占名额
    join(&env, "持邀请码").await;
    assert_eq!(count(&env, "open_signups").await, before.2 + 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn last_quota_slot_goes_to_exactly_one_of_two_concurrent_signups() {
    let gh = FakeGithub::start().await;
    let env = setup_signup(
        &gh,
        Some(OpenSignup {
            daily_limit: 1,
            min_github_days: 30,
        }),
    )
    .await;
    let (s1, c1) = start(&env, "甲").await.unwrap();
    let (s2, c2) = start(&env, "乙").await.unwrap();
    gh.grant("ca", 7001, "alpha");
    gh.grant("cb", 7002, "beta");
    let q1 = format!("/auth/github/callback?code=ca&state={s1}");
    let q2 = format!("/auth/github/callback?code=cb&state={s2}");
    let (k1, k2) = ([c1.as_str()], [c2.as_str()]);
    let (a, b) = tokio::join!(navigate(&env.app, &q1, &k1), navigate(&env.app, &q2, &k2),);
    let mut results = [a.location().to_owned(), b.location().to_owned()];
    results.sort();
    assert_eq!(results[0], "/?auth=SIGNUP_FULL", "{results:?}");
    assert!(results[1].ends_with("?auth=github_join_ok"), "{results:?}");
    assert_eq!(rows(&env).await, (1, 1, 1));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn signup_closed_or_bad_nickname_never_reaches_github() {
    let gh = FakeGithub::start().await;
    let env = setup_signup(&gh, None).await;
    assert_eq!(
        start(&env, "阿木").await.unwrap_err(),
        "/?auth=SIGNUP_CLOSED"
    );
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/auth/providers",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(r.body["openSignup"], false);
    cleanup(env).await;

    let env = setup_signup(&gh, Some(OPEN)).await;
    let back = start(&env, "   ").await.unwrap_err();
    assert!(back.starts_with("/?auth="), "{back}");
    assert_ne!(back, "/?auth=SIGNUP_CLOSED");
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/auth/providers",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(r.body["openSignup"], true);
    assert_eq!(r.body["github"], true);
    assert_eq!(gh.exchanges(), 0);
    cleanup(env).await;
}
