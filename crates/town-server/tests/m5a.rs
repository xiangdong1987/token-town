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
    assert_eq!(r.body, json!({ "github": false, "openSignup": false }));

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

// ---------- GitHub OAuth 网页流程（用本地假 GitHub） ----------

const OAUTH_COOKIE: &str = "town_oauth";

/// 百分号编码（测试里给昵称用）。
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn query_param(url: &str, name: &str) -> Option<String> {
    url.split_once('?')?
        .1
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
        .map(str::to_owned)
}

/// 发起 OAuth，返回 (state, `town_oauth=…`)。
async fn start(env: &Env, gh: &FakeGithub, query: &str, session: Option<&str>) -> (String, String) {
    let nav = navigate(
        &env.app,
        &format!("/auth/github/start?{query}"),
        session.as_slice(),
    )
    .await;
    assert_eq!(nav.status, StatusCode::FOUND, "{:?}", nav.location);
    let loc = nav.location();
    assert!(
        loc.starts_with(&format!("{}/login/oauth/authorize?", gh.base)),
        "{loc}"
    );
    let state = query_param(loc, "state").expect("state");
    (state, nav.cookie(OAUTH_COOKIE).expect("oauth cookie"))
}

async fn callback(env: &Env, query: &str, cookies: &[&str]) -> Nav {
    let nav = navigate(&env.app, &format!("/auth/github/callback?{query}"), cookies).await;
    assert_eq!(nav.status, StatusCode::FOUND, "{:?}", nav.location);
    // 无论成败都删除 state cookie。
    let removed = nav.raw_cookie(OAUTH_COOKIE).expect("删除 town_oauth");
    assert!(removed.contains("Max-Age=0"), "{removed}");
    assert!(removed.contains("Path=/auth/github"), "{removed}");
    nav
}

/// 完整走一遍：发起 → GitHub 授权（code 对应 (id, login)）→ 回调。
async fn oauth(
    env: &Env,
    gh: &FakeGithub,
    query: &str,
    session: Option<&str>,
    code: &str,
    user: (i64, &str),
) -> Nav {
    let (state, oc) = start(env, gh, query, session).await;
    gh.grant(code, user.0, user.1);
    let mut cookies = vec![oc.as_str()];
    cookies.extend(session);
    callback(env, &format!("code={code}&state={state}"), &cookies).await
}

async fn island_of(env: &Env, cookie: &str) -> i64 {
    let r = settle(env, cookie, "settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["islandId"].as_i64().unwrap()
}

async fn players(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM players")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn github_routes_are_404_when_not_configured() {
    let env = setup().await;
    for uri in [
        "/auth/github/start?intent=login",
        "/auth/github/callback?code=x&state=y",
    ] {
        let nav = navigate(&env.app, uri, &[]).await;
        assert_eq!(nav.status, StatusCode::NOT_FOUND, "{uri}");
        assert!(nav.set_cookies.is_empty());
    }
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn start_redirects_to_github_without_scope() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/auth/providers",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(r.body, json!({ "github": true, "openSignup": false }));

    let nav = navigate(&env.app, "/auth/github/start?intent=login", &[]).await;
    assert_eq!(nav.status, StatusCode::FOUND);
    let loc = nav.location();
    assert!(
        loc.starts_with(&format!("{}/login/oauth/authorize?", gh.base)),
        "{loc}"
    );
    assert_eq!(query_param(loc, "client_id").unwrap(), FAKE_CLIENT_ID);
    assert_eq!(
        query_param(loc, "redirect_uri").unwrap(),
        enc(&format!("{FAKE_PUBLIC_URL}/auth/github/callback"))
    );
    let state = query_param(loc, "state").unwrap();
    assert_eq!(state.len(), 64);
    assert!(state.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(!loc.contains("scope"), "{loc}");
    assert!(!loc.contains(FAKE_CLIENT_SECRET));

    let raw = nav.raw_cookie(OAUTH_COOKIE).expect("state cookie");
    assert!(!raw.contains(&state), "cookie 只存摘要：{raw}");
    for attr in [
        "HttpOnly",
        "SameSite=Lax",
        "Path=/auth/github",
        "Max-Age=600",
    ] {
        assert!(raw.contains(attr), "{attr} 不在 {raw}");
    }

    // 意图不合法 → 400，不跳转。
    let bad = navigate(&env.app, "/auth/github/start?intent=nonsense", &[]).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn login_with_bound_github_returns_to_own_island() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    let a_id = player_id(&env, &a).await;
    let island = island_of(&env, &a).await;
    let mut tx = env.pool.begin().await.unwrap();
    accounts::bind(&mut tx, a_id, "github", "1001", "amu-old")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // 另一个浏览器：没有会话。
    let nav = oauth(&env, &gh, "intent=login", None, "c1", (1001, "amu")).await;
    assert_eq!(
        nav.location(),
        format!("/island/{island}?auth=github_login_ok")
    );
    let session = nav.cookie("town_session").expect("会话 cookie");
    assert_ne!(session, a);
    let raw = nav.raw_cookie("town_session").unwrap();
    assert!(raw.contains("Max-Age=2592000"), "{raw}");
    let body = me(&env, &session).await;
    assert_eq!(body["player"]["id"], a_id);
    // 用户名每次登录刷新。
    assert_eq!(body["github"], json!({ "login": "amu" }));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn login_with_unbound_github_signs_nobody_in() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    join(&env, "阿木").await;
    let nav = oauth(&env, &gh, "intent=login", None, "c1", (2002, "stranger")).await;
    assert_eq!(nav.location(), "/?auth=github_not_bound");
    assert!(nav.cookie("town_session").is_none());
    assert!(identities(&env).await.is_empty());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn bind_then_rebind_same_github_is_ok() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    let a_id = player_id(&env, &a).await;
    let island = island_of(&env, &a).await;

    let nav = oauth(&env, &gh, "intent=bind", Some(&a), "c1", (1001, "amu")).await;
    assert_eq!(
        nav.location(),
        format!("/island/{island}?auth=github_bind_ok")
    );
    assert!(nav.cookie("town_session").is_none(), "绑定不换会话");
    assert_eq!(me(&env, &a).await["github"], json!({ "login": "amu" }));
    assert_eq!(
        identities(&env).await,
        vec![(a_id, "github".into(), "1001".into(), "amu".into())]
    );

    // 同一个 GitHub 再绑同一位玩家：算成功，不报 PLAYER_ALREADY_BOUND。
    let nav = oauth(&env, &gh, "intent=bind", Some(&a), "c2", (1001, "amu2")).await;
    assert_eq!(
        nav.location(),
        format!("/island/{island}?auth=github_bind_ok")
    );
    assert_eq!(identities(&env).await.len(), 1);
    assert_eq!(me(&env, &a).await["github"], json!({ "login": "amu2" }));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn bind_requires_login() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let nav = navigate(&env.app, "/auth/github/start?intent=bind", &[]).await;
    assert_eq!(nav.status, StatusCode::FOUND);
    assert_eq!(nav.location(), "/?auth=UNAUTHORIZED");
    assert!(nav.cookie(OAUTH_COOKIE).is_none());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn bind_conflicts_redirect_with_code_and_change_nothing() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    let b = join(&env, "小鱼").await;
    let a_island = island_of(&env, &a).await;
    let b_island = island_of(&env, &b).await;
    let nav = oauth(&env, &gh, "intent=bind", Some(&a), "c1", (1001, "amu")).await;
    assert_eq!(
        nav.location(),
        format!("/island/{a_island}?auth=github_bind_ok")
    );
    let before = identities(&env).await;

    // 这个 GitHub 已经绑了阿木。
    let nav = oauth(&env, &gh, "intent=bind", Some(&b), "c2", (1001, "amu")).await;
    assert_eq!(
        nav.location(),
        format!("/island/{b_island}?auth=GITHUB_ALREADY_BOUND")
    );
    // 阿木已经绑了别的 GitHub。
    let nav = oauth(&env, &gh, "intent=bind", Some(&a), "c3", (2002, "other")).await;
    assert_eq!(
        nav.location(),
        format!("/island/{a_island}?auth=PLAYER_ALREADY_BOUND")
    );
    assert_eq!(identities(&env).await, before);
    assert_eq!(me(&env, &b).await["github"], Value::Null);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn bind_callback_with_another_session_is_rejected() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    let b = join(&env, "小鱼").await;

    // 阿木发起绑定，回调时浏览器里换成了小鱼的会话。
    let (state, oc) = start(&env, &gh, "intent=bind", Some(&a)).await;
    gh.grant("c1", 1001, "amu");
    let nav = callback(&env, &format!("code=c1&state={state}"), &[&oc, &b]).await;
    assert!(
        nav.location().ends_with("auth=AUTH_STATE_INVALID"),
        "{}",
        nav.location()
    );
    // 会话丢了也不行。
    let (state, oc) = start(&env, &gh, "intent=bind", Some(&a)).await;
    let nav = callback(&env, &format!("code=c1&state={state}"), &[&oc]).await;
    assert_eq!(nav.location(), "/?auth=AUTH_STATE_INVALID");

    assert_eq!(gh.exchanges(), 0, "state 不符时不去 GitHub 换令牌");
    assert!(identities(&env).await.is_empty());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn join_with_github_creates_player_island_and_binding() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let code = town_server::create_invites(&env.pool, 1)
        .await
        .unwrap()
        .remove(0);
    let query = format!("intent=join&code={code}&nickname={}", enc("阿木"));
    let nav = oauth(&env, &gh, &query, None, "c1", (1001, "amu")).await;
    let loc = nav.location().to_owned();
    let island: i64 = loc
        .strip_prefix("/island/")
        .and_then(|r| r.strip_suffix("?auth=github_join_ok"))
        .unwrap_or_else(|| panic!("{loc}"))
        .parse()
        .unwrap();
    let session = nav.cookie("town_session").expect("会话 cookie");
    let body = me(&env, &session).await;
    assert_eq!(body["player"]["nickname"], "阿木");
    assert_eq!(body["member"]["islandId"], island);
    assert_eq!(body["member"]["balance"], 100);
    assert_eq!(body["github"], json!({ "login": "amu" }));

    // 邀请码已用掉。
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/invites/redeem",
        None,
        None,
        Some(json!({"code": code, "nickname": "小鱼"})),
    )
    .await;
    assert_err(&r, StatusCode::FORBIDDEN, "INVITE_INVALID");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn join_with_already_bound_github_keeps_invite_unused() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    oauth(&env, &gh, "intent=bind", Some(&a), "c1", (1001, "amu")).await;
    let before = (players(&env).await, identities(&env).await);

    let code = town_server::create_invites(&env.pool, 1)
        .await
        .unwrap()
        .remove(0);
    let query = format!("intent=join&code={code}&nickname={}", enc("小鱼"));
    let nav = oauth(&env, &gh, &query, None, "c2", (1001, "amu")).await;
    assert_eq!(
        nav.location(),
        format!("/join?code={code}&auth=GITHUB_ALREADY_BOUND")
    );
    assert!(nav.cookie("town_session").is_none());
    assert_eq!((players(&env).await, identities(&env).await), before);
    let islands: i64 = sqlx::query_scalar("SELECT count(*) FROM islands")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(islands, 0);

    // 邀请码仍可再用。
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/invites/redeem",
        None,
        None,
        Some(json!({"code": code, "nickname": "小鱼"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn join_rejects_bad_invite_or_nickname() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let code = town_server::create_invites(&env.pool, 1)
        .await
        .unwrap()
        .remove(0);

    // 发起时就能发现的问题不去 GitHub。
    let nav = navigate(
        &env.app,
        &format!("/auth/github/start?intent=join&code={code}&nickname=%20"),
        &[],
    )
    .await;
    assert_eq!(
        nav.location(),
        format!("/join?code={code}&auth=INVALID_TEXT")
    );
    let forged = "ab".repeat(32);
    let nav = navigate(
        &env.app,
        &format!("/auth/github/start?intent=join&code={forged}&nickname=amu"),
        &[],
    )
    .await;
    assert_eq!(
        nav.location(),
        format!("/join?code={forged}&auth=INVITE_INVALID")
    );

    // 发起后、回调前邀请码被别人用掉。
    let (state, oc) = start(
        &env,
        &gh,
        &format!("intent=join&code={code}&nickname=amu"),
        None,
    )
    .await;
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/invites/redeem",
        None,
        None,
        Some(json!({"code": code, "nickname": "小鱼"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    gh.grant("c1", 1001, "amu");
    let nav = callback(&env, &format!("code=c1&state={state}"), &[&oc]).await;
    assert_eq!(
        nav.location(),
        format!("/join?code={code}&auth=INVITE_INVALID")
    );
    assert!(nav.cookie("town_session").is_none());
    assert!(identities(&env).await.is_empty());
    assert_eq!(players(&env).await, 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn callback_rejects_missing_wrong_expired_or_replayed_state() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    let a_id = player_id(&env, &a).await;
    let mut tx = env.pool.begin().await.unwrap();
    accounts::bind(&mut tx, a_id, "github", "1001", "amu")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    gh.grant("c1", 1001, "amu");

    let invalid = |nav: &Nav| {
        assert_eq!(nav.location(), "/?auth=AUTH_STATE_INVALID");
        assert!(nav.cookie("town_session").is_none());
    };
    let (state, oc) = start(&env, &gh, "intent=login", None).await;
    // 没有 state cookie。
    invalid(&callback(&env, &format!("code=c1&state={state}"), &[]).await);
    // 没有 state 参数。
    invalid(&callback(&env, "code=c1", &[&oc]).await);
    // state 不符（例如别的浏览器发起的）。
    let (other, _) = start(&env, &gh, "intent=login", None).await;
    invalid(&callback(&env, &format!("code=c1&state={other}"), &[&oc]).await);
    // 乱写的 cookie。
    invalid(
        &callback(
            &env,
            &format!("code=c1&state={state}"),
            &["town_oauth=garbage"],
        )
        .await,
    );
    // 过期：把 cookie 里的到期时间改到过去（cookie 格式：v1.摘要.意图.到期秒.玩家.邀请码.昵称）。
    let mut parts: Vec<String> = oc.split('.').map(str::to_owned).collect();
    parts[3] = "1".into();
    let expired = parts.join(".");
    invalid(&callback(&env, &format!("code=c1&state={state}"), &[&expired]).await);
    assert_eq!(gh.exchanges(), 0, "state 无效时不去 GitHub 换令牌");

    // 正常一次成功；同一个 state 带着旧 cookie 重放 → 失败。
    let ok = callback(&env, &format!("code=c1&state={state}"), &[&oc]).await;
    assert!(
        ok.location().ends_with("auth=github_login_ok"),
        "{}",
        ok.location()
    );
    gh.grant("c1", 1001, "amu");
    invalid(&callback(&env, &format!("code=c1&state={state}"), &[&oc]).await);
    assert_eq!(gh.exchanges(), 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn github_failures_redirect_with_github_failed() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;

    // GitHub 换令牌接口出错（500、非 JSON）。
    gh.fail_exchange(true);
    let nav = oauth(&env, &gh, "intent=login", None, "c1", (1001, "amu")).await;
    assert_eq!(nav.location(), "/?auth=GITHUB_FAILED");
    gh.fail_exchange(false);

    // 授权码无效（GitHub 以 200 返回 error）。
    let (state, oc) = start(&env, &gh, "intent=login", None).await;
    let nav = callback(&env, &format!("code=nope&state={state}"), &[&oc]).await;
    assert_eq!(nav.location(), "/?auth=GITHUB_FAILED");

    // 玩家在 GitHub 上拒绝授权：没有 code。
    let (state, oc) = start(&env, &gh, "intent=login", None).await;
    let nav = callback(&env, &format!("error=access_denied&state={state}"), &[&oc]).await;
    assert_eq!(nav.location(), "/?auth=GITHUB_FAILED");

    // join 失败时回到入驻页，邀请码不消耗。
    let code = town_server::create_invites(&env.pool, 1)
        .await
        .unwrap()
        .remove(0);
    gh.fail_exchange(true);
    let nav = oauth(
        &env,
        &gh,
        &format!("intent=join&code={code}&nickname=amu"),
        None,
        "c2",
        (1001, "amu"),
    )
    .await;
    assert_eq!(
        nav.location(),
        format!("/join?code={code}&auth=GITHUB_FAILED")
    );
    assert_eq!(players(&env).await, 0);
    assert!(nav.cookie("town_session").is_none());
    cleanup(env).await;
}

async fn used_states(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM oauth_states_used")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn forged_far_future_state_cookie_is_rejected_without_db_rows() {
    use sha2::{Digest, Sha256};
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let state = "forged-state";
    let hash = hex::encode(Sha256::digest(state.as_bytes()));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for exp in [
        (now + 3600).to_string(),
        i64::MAX.to_string(),
        "99999999999999999999999".to_owned(),
        "-1".to_owned(),
    ] {
        let cookie = format!("town_oauth=v1.{hash}.login.{exp}...");
        // 不带 code：若通过校验会落到 GITHUB_FAILED 并写库。
        let nav = callback(&env, &format!("state={state}"), &[&cookie]).await;
        assert_eq!(nav.location(), "/?auth=AUTH_STATE_INVALID", "exp={exp}");
    }
    assert_eq!(used_states(&env).await, 0, "伪造的 cookie 不留库记录");
    assert_eq!(gh.exchanges(), 0);

    // 正常 state 写入的到期时间不超过 10 分钟。
    let (st, oc) = start(&env, &gh, "intent=login", None).await;
    callback(&env, &format!("state={st}"), &[&oc]).await;
    let within: bool = sqlx::query_scalar(
        "SELECT bool_and(expires_at <= now() + interval '600 seconds') FROM oauth_states_used",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(within);
    assert_eq!(used_states(&env).await, 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn tampered_nickname_in_state_cookie_is_rechecked() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let code = town_server::create_invites(&env.pool, 1)
        .await
        .unwrap()
        .remove(0);
    let (state, oc) = start(
        &env,
        &gh,
        &format!("intent=join&code={code}&nickname=amu"),
        None,
    )
    .await;
    // 把昵称字段改成三个空格。
    let mut parts: Vec<String> = oc.split('.').map(str::to_owned).collect();
    parts[6] = hex::encode("   ");
    let tampered = parts.join(".");
    gh.grant("c1", 1001, "amu");
    let nav = callback(&env, &format!("code=c1&state={state}"), &[&tampered]).await;
    assert_eq!(
        nav.location(),
        format!("/join?code={code}&auth=INVALID_TEXT")
    );
    assert_eq!(players(&env).await, 0);
    assert!(identities(&env).await.is_empty());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn github_login_returns_to_authorize_page() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    let a_id = player_id(&env, &a).await;
    let mut tx = env.pool.begin().await.unwrap();
    accounts::bind(&mut tx, a_id, "github", "1001", "amu")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let q = format!(
        "intent=login&return_to={}",
        enc("/oauth/authorize?client_id=a&state=b")
    );
    let (_, oc) = start(&env, &gh, &q, None).await;
    // cookie 体积有界。
    assert!(oc.len() < 400, "{}", oc.len());
    let nav = oauth(&env, &gh, &q, None, "c1", (1001, "amu")).await;
    assert_eq!(nav.location(), "/oauth/authorize?client_id=a&state=b");
    assert!(nav.cookie("town_session").is_some());
    // 登录失败（没绑定）不回跳。
    let nav = oauth(&env, &gh, &q, None, "c2", (2002, "stranger")).await;
    assert_eq!(nav.location(), "/?auth=github_not_bound");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn github_return_to_rejects_offsite() {
    let gh = FakeGithub::start().await;
    let env = setup_github(&gh).await;
    let a = join(&env, "阿木").await;
    let a_id = player_id(&env, &a).await;
    let island = island_of(&env, &a).await;
    let mut tx = env.pool.begin().await.unwrap();
    accounts::bind(&mut tx, a_id, "github", "1001", "amu")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let want = format!("/island/{island}?auth=github_login_ok");
    let too_long = format!("/oauth/authorize?x={}", "a".repeat(1100));
    for (i, bad) in [
        "https://evil",
        "//evil",
        "/island/1",
        "/oauth/authorize?\\evil",
        "/oauth/authorize?x=//evil",
        "/oauth/authorize?a=b\r\nSet-Cookie: x=1",
        too_long.as_str(),
    ]
    .iter()
    .enumerate()
    {
        let q = format!("intent=login&return_to={}", enc(bad));
        let nav = oauth(&env, &gh, &q, None, &format!("r{i}"), (1001, "amu")).await;
        assert_eq!(nav.location(), want, "{bad}");
    }
    cleanup(env).await;
}
