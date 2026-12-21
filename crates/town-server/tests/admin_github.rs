//! 运营后台的 GitHub 登录：命令行绑定、回调签票据、凭票据加验证码登录。

mod common;

use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use town_server::admin::{
    AccountError, Credentials, Role, create_admin, disable_admin, link_github, unlink_github,
};

const TICKET: &str = "town_admin_ticket";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn query_param(url: &str, name: &str) -> Option<String> {
    url.split_once('?')?
        .1
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
        .map(str::to_owned)
}

/// 发起 → GitHub 授权（code 对应 (id, login)）→ 回调，返回回调的跳转。
async fn oauth(
    env: &Env,
    gh: &FakeGithub,
    query: &str,
    session: Option<&str>,
    code: &str,
    user: (i64, &str),
) -> Nav {
    let nav = navigate(
        &env.app,
        &format!("/auth/github/start?{query}"),
        session.as_slice(),
    )
    .await;
    assert_eq!(nav.status, StatusCode::FOUND, "{:?}", nav.location);
    let state = query_param(nav.location(), "state").expect("state");
    let oc = nav.cookie("town_oauth").expect("oauth cookie");
    gh.grant(code, user.0, user.1);
    let mut cookies = vec![oc.as_str()];
    cookies.extend(session);
    let nav = navigate(
        &env.app,
        &format!("/auth/github/callback?code={code}&state={state}"),
        &cookies,
    )
    .await;
    assert_eq!(nav.status, StatusCode::FOUND, "{:?}", nav.location);
    nav
}

/// 运营的 GitHub 登录第一步，返回票据 cookie（`town_admin_ticket=…`）。
async fn admin_oauth(env: &Env, gh: &FakeGithub, code: &str, user: (i64, &str)) -> Option<String> {
    let nav = oauth(env, gh, "intent=admin", None, code, user).await;
    match nav.cookie(TICKET) {
        Some(t) => {
            assert_eq!(nav.location(), "/admin/?auth=github_totp");
            let raw = nav.raw_cookie(TICKET).unwrap();
            for attr in [
                "Path=/admin",
                "HttpOnly",
                "Secure",
                "SameSite=Strict",
                "Max-Age=300",
            ] {
                assert!(raw.contains(attr), "{raw}");
            }
            assert!(nav.cookie("town_admin").is_none());
            Some(t)
        }
        None => {
            assert_eq!(nav.location(), "/admin/?auth=ADMIN_GITHUB_NOT_LINKED");
            assert!(nav.cookie("town_admin").is_none());
            None
        }
    }
}

async fn login_github(env: &Env, ticket: Option<&str>, code: &str) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/admin/v1/login/github",
        ticket,
        None,
        Some(json!({"code": code})),
    )
    .await
}

fn set_cookie(r: &Reply, name: &str) -> Option<String> {
    r.headers
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .find(|c| c.starts_with(&format!("{name}=")))
}

fn assert_err(r: &Reply, status: StatusCode, code: &str) {
    assert_eq!(r.status, status, "{}", r.body);
    assert_eq!(r.body["code"], code, "{}", r.body);
}

async fn ops(env: &Env) -> Credentials {
    let creds = create_admin(&env.pool, "ops", Role::Operator)
        .await
        .unwrap();
    link_github(&env.pool, "ops", 4242, "octo").await.unwrap();
    creds
}

async fn github_id(env: &Env, name: &str) -> Option<i64> {
    sqlx::query_scalar("SELECT github_id FROM admin_users WHERE username = $1")
        .bind(name)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn link_github_binds_by_id_and_rejects_duplicates() {
    let env = setup().await;
    create_admin(&env.pool, "ops", Role::Operator)
        .await
        .unwrap();
    create_admin(&env.pool, "ops2", Role::Viewer).await.unwrap();

    link_github(&env.pool, "ops", 42, "octo").await.unwrap();
    assert_eq!(github_id(&env, "ops").await, Some(42));
    // 重复绑同一个账号算成功
    link_github(&env.pool, "ops", 42, "octo").await.unwrap();

    let e = link_github(&env.pool, "ops2", 42, "octo")
        .await
        .unwrap_err();
    assert!(matches!(e, AccountError::GithubTaken), "{e}");
    assert_eq!(github_id(&env, "ops2").await, None);

    let e = link_github(&env.pool, "nobody", 7, "x").await.unwrap_err();
    assert!(matches!(e, AccountError::NotFound), "{e}");

    unlink_github(&env.pool, "ops").await.unwrap();
    assert_eq!(github_id(&env, "ops").await, None);
    assert!(matches!(
        unlink_github(&env.pool, "nobody").await.unwrap_err(),
        AccountError::NotFound
    ));
    cleanup(env).await;
}

#[tokio::test]
async fn lookup_user_reads_public_profile() {
    let gh = FakeGithub::start().await;
    gh.profile(42, "octo");
    assert_eq!(
        town_server::lookup_github_user(&gh.base, "octo")
            .await
            .unwrap(),
        (42, "octo".to_owned())
    );
    assert!(
        town_server::lookup_github_user(&gh.base, "ghost")
            .await
            .is_err()
    );
    // 不合法的用户名不发请求
    assert!(
        town_server::lookup_github_user(&gh.base, "../user")
            .await
            .is_err()
    );
    assert!(town_server::lookup_github_user(&gh.base, "").await.is_err());
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn github_admin_login_needs_link_and_totp() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let creds = ops(&env).await;

    // 没绑定的 GitHub 拿不到票据
    assert!(
        admin_oauth(&env, &gh, "c0", (999, "stranger"))
            .await
            .is_none()
    );

    // 玩家账号上绑的 GitHub 也不行
    let player = join(&env, "阿木").await;
    let nav = oauth(
        &env,
        &gh,
        "intent=bind",
        Some(&player),
        "cb",
        (777, "gamer"),
    )
    .await;
    assert!(
        nav.location().contains("auth=github_bind_ok"),
        "{:?}",
        nav.location
    );
    assert!(admin_oauth(&env, &gh, "c1", (777, "gamer")).await.is_none());

    // 绑定的 GitHub：先拿票据，再凭验证码登录
    let ticket = admin_oauth(&env, &gh, "c2", (4242, "octo-renamed"))
        .await
        .expect("ticket");
    let r = login_github(&env, Some(&ticket), "000000").await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    let r = login_github(&env, Some(&ticket), &creds.code_at(now())).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["username"], "ops");
    assert_eq!(r.body["role"], "operator");
    let session = set_cookie(&r, "town_admin").expect("town_admin");
    let removed = set_cookie(&r, TICKET).expect("删除票据");
    assert!(
        removed.contains("Max-Age=0") && removed.contains("Path=/admin"),
        "{removed}"
    );
    let session = session.split(';').next().unwrap().to_owned();
    let me = call(
        &env.app,
        Method::GET,
        "/admin/v1/me",
        Some(&session),
        None,
        None,
    )
    .await;
    assert_eq!(me.body["username"], "ops");
    // 展示用的 GitHub 用户名已刷新
    let login: Option<String> =
        sqlx::query_scalar("SELECT github_login FROM admin_users WHERE username = 'ops'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(login.as_deref(), Some("octo-renamed"));

    // 票据只能用一次；没有票据也不行
    let r = login_github(&env, Some(&ticket), &creds.code_at(now() + 30)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");
    let r = login_github(&env, None, &creds.code_at(now() + 30)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");
    let r = login_github(
        &env,
        Some("town_admin_ticket=forged"),
        &creds.code_at(now() + 30),
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn github_admin_ticket_expires_disabled_and_locked() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let creds = ops(&env).await;

    // 过期的票据
    let ticket = admin_oauth(&env, &gh, "c1", (4242, "octo")).await.unwrap();
    sqlx::query("UPDATE admin_login_tickets SET expires_at = now() - interval '1 second'")
        .execute(&env.pool)
        .await
        .unwrap();
    let r = login_github(&env, Some(&ticket), &creds.code_at(now())).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");

    // 错 5 次锁定（与密码登录共用计数），锁定期间正确验证码也不行
    let ticket = admin_oauth(&env, &gh, "c2", (4242, "octo")).await.unwrap();
    for _ in 0..5 {
        let r = login_github(&env, Some(&ticket), "000000").await;
        assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    }
    let r = login_github(&env, Some(&ticket), &creds.code_at(now())).await;
    assert_err(&r, StatusCode::TOO_MANY_REQUESTS, "ADMIN_LOCKED");

    // 停用后 GitHub 回调不再签票据，已签的票据也作废
    let ticket2 = admin_oauth(&env, &gh, "c3", (4242, "octo")).await.unwrap();
    disable_admin(&env.pool, "ops").await.unwrap();
    assert!(admin_oauth(&env, &gh, "c4", (4242, "octo")).await.is_none());
    let r = login_github(&env, Some(&ticket2), &creds.code_at(now())).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn unlink_rebind_and_reset_cancel_outstanding_tickets() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let creds = ops(&env).await;
    let t = now();

    // 解绑后，之前签发的票据不能再用
    let ticket = admin_oauth(&env, &gh, "c1", (4242, "octo")).await.unwrap();
    unlink_github(&env.pool, "ops").await.unwrap();
    let r = login_github(&env, Some(&ticket), &creds.code_at(t)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");

    // 改绑到另一个 GitHub 后，旧 GitHub 的票据作废
    link_github(&env.pool, "ops", 4242, "octo").await.unwrap();
    let ticket = admin_oauth(&env, &gh, "c2", (4242, "octo")).await.unwrap();
    link_github(&env.pool, "ops", 5151, "other").await.unwrap();
    let r = login_github(&env, Some(&ticket), &creds.code_at(t)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");

    // 停用再重置（重新启用）后，停用前的票据也作废
    let ticket = admin_oauth(&env, &gh, "c3", (5151, "other")).await.unwrap();
    disable_admin(&env.pool, "ops").await.unwrap();
    let fresh = town_server::admin::reset_admin(&env.pool, "ops")
        .await
        .unwrap();
    let r = login_github(&env, Some(&ticket), &fresh.code_at(t)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_GITHUB_TICKET_INVALID");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn login_methods_reports_github() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let r = call(
        &env.app,
        Method::GET,
        "/admin/v1/login/methods",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(r.body, json!({"github": true}));
    cleanup(env).await;
    let env = setup().await;
    let r = call(
        &env.app,
        Method::GET,
        "/admin/v1/login/methods",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(r.body, json!({"github": false}));
    cleanup(env).await;
}
