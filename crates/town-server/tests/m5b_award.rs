//! M5b 发奖：`town-server award` 按合并的 PR 给作者发游戏币。
//!
//! 数据库用例直接构造 `PullRequest` 调 `award`，不联网；`fetch_pr` 与命令行用例指向本地假 GitHub。
//! 需要 PostgreSQL 的用例带 `#[ignore]`，运行方式同 m1.rs。

mod common;

use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use common::*;
use serde_json::{Value, json};
use sqlx::PgPool;
use town_server::admin::{Role, create_admin, disable_admin};
use town_server::award::{AwardError, PullRequest, award, fetch_pr};

const REPO: &str = "owner/repo";
const OPERATOR: &str = "ops";

fn pr(number: u64, author_id: i64, login: &str) -> PullRequest {
    PullRequest {
        repo: REPO.to_owned(),
        number,
        title: "新装饰：小风车".to_owned(),
        merged: true,
        author_id,
        author_login: login.to_owned(),
    }
}

async fn world_id(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT id FROM worlds WHERE name = 'default'")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 入驻（余额 100）并绑定 GitHub 账号，返回玩家编号。
async fn bound_member(env: &Env, nickname: &str, github_id: i64, login: &str) -> i64 {
    let cookie = join(env, nickname).await;
    let r = settle(env, &cookie, "settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let id = me(env, &cookie).await["player"]["id"].as_i64().unwrap();
    bind(env, id, github_id, login).await;
    id
}

async fn bind(env: &Env, player_id: i64, github_id: i64, login: &str) {
    sqlx::query(
        "INSERT INTO external_identities (player_id, provider, subject, login) VALUES ($1, 'github', $2, $3)",
    )
    .bind(player_id)
    .bind(github_id.to_string())
    .bind(login)
    .execute(&env.pool)
    .await
    .unwrap();
}

async fn balance(env: &Env, player_id: i64) -> i32 {
    sqlx::query_scalar("SELECT balance FROM memberships WHERE player_id = $1")
        .bind(player_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

/// (账本行数, 处置记录行数, 发奖记录行数)
async fn counts(env: &Env) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM ledger), (SELECT count(*) FROM admin_actions),
                (SELECT count(*) FROM pr_awards)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

/// 新库 + 一个 operator + 一位已绑定的成员（GitHub 编号 4242）。
async fn ready() -> (Env, i64, i64) {
    let env = setup().await;
    create_admin(&env.pool, OPERATOR, Role::Operator)
        .await
        .unwrap();
    let wid = world_id(&env.pool).await;
    let pid = bound_member(&env, "阿木", 4242, "amu").await;
    (env, wid, pid)
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn award_credits_bound_author() {
    let (env, wid, pid) = ready().await;
    let before = counts(&env).await;
    let out = award(&env.pool, wid, &pr(7, 4242, "amu"), 50, OPERATOR, None)
        .await
        .unwrap();
    assert_eq!(out.player_id, pid);
    assert_eq!(out.nickname, "阿木");
    assert_eq!(out.amount, 50);
    assert_eq!(out.balance, 150);
    assert_eq!(balance(&env, pid).await, 150);
    let after = counts(&env).await;
    assert_eq!(after, (before.0 + 1, before.1 + 1, before.2 + 1));

    let (delta, reason, balance_after, action): (i32, String, i32, Option<i64>) = sqlx::query_as(
        "SELECT delta, reason, balance_after, admin_action_id FROM ledger ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        (delta, reason.as_str(), balance_after),
        (50, "pr_award", 150)
    );
    assert_eq!(action, Some(out.action_id));

    let (kind, target, why, payload, key): (String, Option<i64>, String, Value, String) =
        sqlx::query_as(
            "SELECT action, target_player_id, reason, payload, idempotency_key FROM admin_actions WHERE id = $1",
        )
        .bind(out.action_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(kind, "award");
    assert_eq!(target, Some(pid));
    assert_eq!(why, "合并贡献 PR #7");
    assert_eq!(
        payload,
        json!({"repo": REPO, "pr": 7, "title": "新装饰：小风车", "authorLogin": "amu",
               "authorId": 4242, "amount": 50})
    );
    assert_eq!(key, "award:owner/repo#7");

    let row: (String, i64, i64, i64, i32) =
        sqlx::query_as("SELECT repo, pr_number, admin_action_id, player_id, amount FROM pr_awards")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(row, (REPO.to_owned(), 7, out.action_id, pid, 50));

    // 发奖记录只追加。
    assert!(
        sqlx::query("DELETE FROM pr_awards")
            .execute(&env.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE pr_awards SET amount = 1")
            .execute(&env.pool)
            .await
            .is_err()
    );
    // 一条处置记录只对应一笔发奖：同一 admin_action_id 的第二行被数据库拒绝。
    let dup = sqlx::query(
        "INSERT INTO pr_awards (repo, pr_number, admin_action_id, player_id, amount)
         VALUES ($1, 8, $2, $3, 50)",
    )
    .bind(REPO)
    .bind(out.action_id)
    .bind(pid)
    .execute(&env.pool)
    .await;
    assert!(
        matches!(&dup, Err(sqlx::Error::Database(d)) if d.is_unique_violation()),
        "{dup:?}"
    );
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn custom_reason_is_recorded() {
    let (env, wid, _) = ready().await;
    let out = award(
        &env.pool,
        wid,
        &pr(8, 4242, "amu"),
        5,
        OPERATOR,
        Some("  首张贡献图  "),
    )
    .await
    .unwrap();
    let why: String = sqlx::query_scalar("SELECT reason FROM admin_actions WHERE id = $1")
        .bind(out.action_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(why, "首张贡献图");
    let long = "长".repeat(501);
    let before = counts(&env).await;
    let e = award(
        &env.pool,
        wid,
        &pr(9, 4242, "amu"),
        5,
        OPERATOR,
        Some(&long),
    )
    .await
    .unwrap_err();
    assert!(matches!(e, AwardError::InvalidReason), "{e:?}");
    assert_eq!(counts(&env).await, before);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn second_award_is_rejected() {
    let (env, wid, pid) = ready().await;
    let first = award(&env.pool, wid, &pr(7, 4242, "amu"), 50, OPERATOR, None)
        .await
        .unwrap();
    let before = counts(&env).await;
    let e = award(&env.pool, wid, &pr(7, 4242, "amu"), 80, OPERATOR, None)
        .await
        .unwrap_err();
    match e {
        AwardError::AlreadyAwarded { action_id } => assert_eq!(action_id, first.action_id),
        other => panic!("{other:?}"),
    }
    assert!(
        e_text(&env, wid)
            .await
            .contains(&format!("#{}", first.action_id))
    );
    assert_eq!(balance(&env, pid).await, 150);
    assert_eq!(counts(&env).await, before);
    cleanup(env).await;
}

/// 再发一次同一个 PR 的中文说明。
async fn e_text(env: &Env, wid: i64) -> String {
    award(&env.pool, wid, &pr(7, 4242, "amu"), 1, OPERATOR, None)
        .await
        .unwrap_err()
        .to_string()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn concurrent_award_pays_once() {
    let (env, wid, pid) = ready().await;
    // 另一位 operator 同时发：不同运营的幂等键不冲突，只靠 pr_awards 主键挡住。
    create_admin(&env.pool, "ops2", Role::Operator)
        .await
        .unwrap();
    for round in 0..5u64 {
        let number = 100 + round;
        let tasks: Vec<_> = [OPERATOR, "ops2", OPERATOR, "ops2"]
            .into_iter()
            .map(|admin| {
                let pool = env.pool.clone();
                tokio::spawn(async move {
                    award(&pool, wid, &pr(number, 4242, "amu"), 10, admin, None).await
                })
            })
            .collect();
        let mut ok = 0;
        for t in tasks {
            match t.await.unwrap() {
                Ok(_) => ok += 1,
                Err(AwardError::AlreadyAwarded { .. }) => {}
                Err(other) => panic!("{other:?}"),
            }
        }
        assert_eq!(ok, 1, "PR #{number}");
    }
    assert_eq!(balance(&env, pid).await, 150);
    let (_, actions, awards) = counts(&env).await;
    assert_eq!((actions, awards), (5, 5));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn same_pr_number_in_other_repo_is_separate() {
    let (env, wid, pid) = ready().await;
    award(&env.pool, wid, &pr(7, 4242, "amu"), 10, OPERATOR, None)
        .await
        .unwrap();
    let mut other = pr(7, 4242, "amu");
    other.repo = "someone/fork".to_owned();
    award(&env.pool, wid, &other, 10, OPERATOR, None)
        .await
        .unwrap();
    assert_eq!(balance(&env, pid).await, 120);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn repo_match_is_case_insensitive() {
    let (env, wid, pid) = ready().await;
    let mut upper = pr(7, 4242, "amu");
    upper.repo = "Owner/Repo".to_owned();
    let out = award(&env.pool, wid, &upper, 10, OPERATOR, None)
        .await
        .unwrap();
    let e = award(&env.pool, wid, &pr(7, 4242, "amu"), 10, OPERATOR, None)
        .await
        .unwrap_err();
    assert!(matches!(e, AwardError::AlreadyAwarded { action_id } if action_id == out.action_id));
    let (repo, payload_repo): (String, Value) = sqlx::query_as(
        "SELECT w.repo, a.payload->'repo' FROM pr_awards w JOIN admin_actions a ON a.id = w.admin_action_id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(repo, "owner/repo");
    assert_eq!(payload_repo, "owner/repo");
    assert_eq!(balance(&env, pid).await, 110);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn invalid_repo_is_rejected() {
    let (env, wid, _) = ready().await;
    let before = counts(&env).await;
    for bad in [
        "owner",
        "owner/repo/x",
        "../x",
        "a b/c",
        "owner/",
        "/repo",
        "owner/..",
    ] {
        let mut p = pr(7, 4242, "amu");
        p.repo = bad.to_owned();
        let e = award(&env.pool, wid, &p, 10, OPERATOR, None)
            .await
            .unwrap_err();
        assert!(matches!(e, AwardError::InvalidRepo), "{bad}: {e:?}");
    }
    assert_eq!(counts(&env).await, before);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn unmerged_pr_is_rejected() {
    let (env, wid, pid) = ready().await;
    let before = counts(&env).await;
    let mut p = pr(7, 4242, "amu");
    p.merged = false;
    let e = award(&env.pool, wid, &p, 10, OPERATOR, None)
        .await
        .unwrap_err();
    assert!(matches!(e, AwardError::NotMerged), "{e:?}");
    assert_eq!(counts(&env).await, before);
    assert_eq!(balance(&env, pid).await, 100);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn unbound_author_is_rejected() {
    let (env, wid, _) = ready().await;
    let before = counts(&env).await;
    let e = award(&env.pool, wid, &pr(7, 9999, "stranger"), 10, OPERATOR, None)
        .await
        .unwrap_err();
    assert!(
        matches!(&e, AwardError::AuthorNotBound { login } if login == "stranger"),
        "{e:?}"
    );
    let text = e.to_string();
    assert!(
        text.contains("stranger") && text.contains("尚未绑定"),
        "{text}"
    );
    assert_eq!(counts(&env).await, before);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn non_member_is_rejected() {
    let (env, wid, _) = ready().await;
    // 绑定了 GitHub，但没入驻本世界。
    let cookie = join(&env, "路人").await;
    let id = me(&env, &cookie).await["player"]["id"].as_i64().unwrap();
    bind(&env, id, 777, "walker").await;
    let before = counts(&env).await;
    let e = award(&env.pool, wid, &pr(7, 777, "walker"), 10, OPERATOR, None)
        .await
        .unwrap_err();
    assert!(matches!(e, AwardError::NotMember), "{e:?}");
    assert_eq!(counts(&env).await, before);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn award_matches_by_numeric_id_not_login() {
    let (env, wid, pid) = ready().await;
    // 绑定时叫 amu，后来改名 amu-new；编号不变。
    award(&env.pool, wid, &pr(7, 4242, "amu-new"), 10, OPERATOR, None)
        .await
        .unwrap();
    assert_eq!(balance(&env, pid).await, 110);
    // 别人改名成 amu：编号不同，不算。
    let e = award(&env.pool, wid, &pr(8, 5555, "amu"), 10, OPERATOR, None)
        .await
        .unwrap_err();
    assert!(matches!(e, AwardError::AuthorNotBound { .. }), "{e:?}");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn amount_bounds() {
    let (env, wid, pid) = ready().await;
    let before = counts(&env).await;
    for bad in [0, -1, 100_001, i64::MAX, i64::MIN] {
        let e = award(&env.pool, wid, &pr(7, 4242, "amu"), bad, OPERATOR, None)
            .await
            .unwrap_err();
        assert!(matches!(e, AwardError::InvalidAmount), "{bad}: {e:?}");
    }
    assert_eq!(counts(&env).await, before);
    award(&env.pool, wid, &pr(7, 4242, "amu"), 1, OPERATOR, None)
        .await
        .unwrap();
    award(&env.pool, wid, &pr(8, 4242, "amu"), 100_000, OPERATOR, None)
        .await
        .unwrap();
    assert_eq!(balance(&env, pid).await, 100_101);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn balance_overflow_is_rejected() {
    let (env, wid, pid) = ready().await;
    sqlx::query("UPDATE memberships SET balance = $1 WHERE player_id = $2")
        .bind(i32::MAX - 5)
        .bind(pid)
        .execute(&env.pool)
        .await
        .unwrap();
    let before = counts(&env).await;
    let e = award(&env.pool, wid, &pr(7, 4242, "amu"), 10, OPERATOR, None)
        .await
        .unwrap_err();
    assert!(matches!(e, AwardError::InvalidAmount), "{e:?}");
    assert_eq!(counts(&env).await, before);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn viewer_or_disabled_or_unknown_admin_is_rejected() {
    let (env, wid, pid) = ready().await;
    create_admin(&env.pool, "watcher", Role::Viewer)
        .await
        .unwrap();
    create_admin(&env.pool, "retired", Role::Operator)
        .await
        .unwrap();
    disable_admin(&env.pool, "retired").await.unwrap();
    let before = counts(&env).await;
    for admin in ["watcher", "retired", "nobody"] {
        let e = award(&env.pool, wid, &pr(7, 4242, "amu"), 10, admin, None)
            .await
            .unwrap_err();
        assert!(matches!(e, AwardError::AdminNotFound), "{admin}: {e:?}");
    }
    assert_eq!(counts(&env).await, before);
    assert_eq!(balance(&env, pid).await, 100);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn frozen_member_still_receives_award() {
    let (env, wid, pid) = ready().await;
    let admin_id: i64 = sqlx::query_scalar("SELECT id FROM admin_users WHERE username = $1")
        .bind(OPERATOR)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let action: i64 = sqlx::query_scalar(
        "INSERT INTO admin_actions (admin_id, world_id, action, target_player_id, reason, payload, idempotency_key, payload_hash)
         VALUES ($1, $2, 'freeze', $3, '测试', '{}', 'freeze-1', '\\x00') RETURNING id",
    )
    .bind(admin_id)
    .bind(wid)
    .bind(pid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO member_flags (world_id, player_id, frozen, reason, admin_action_id) VALUES ($1, $2, true, '测试', $3)",
    )
    .bind(wid)
    .bind(pid)
    .bind(action)
    .execute(&env.pool)
    .await
    .unwrap();
    award(&env.pool, wid, &pr(7, 4242, "amu"), 10, OPERATOR, None)
        .await
        .unwrap();
    assert_eq!(balance(&env, pid).await, 110);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn ledger_constraint_still_binds_reason_to_admin_action() {
    let (env, wid, pid) = ready().await;
    // pr_award 必须关联处置记录；玩家命令的账本行不能冒用这两个原因。
    let command: i64 = sqlx::query_scalar("SELECT command_id FROM ledger WHERE player_id = $1")
        .bind(pid)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    for reason in ["pr_award", "admin_adjust"] {
        let r = sqlx::query(
            "INSERT INTO ledger (command_id, world_id, player_id, delta, reason, balance_after)
             VALUES ($1, $2, $3, 1, $4, 101)",
        )
        .bind(command)
        .bind(wid)
        .bind(pid)
        .bind(reason)
        .execute(&env.pool)
        .await;
        assert!(r.is_err(), "{reason}");
    }
    cleanup(env).await;
}

// ---------- 假 GitHub ----------

#[derive(Default)]
struct Seen {
    user_agent: Option<String>,
    authorization: Option<String>,
}

struct FakeApi {
    base: String,
    seen: Arc<Mutex<Seen>>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for FakeApi {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn pr_json(number: u64, merged: bool, id: i64, login: &str) -> Value {
    json!({
        "number": number, "title": format!("PR {number}"), "merged": merged,
        "user": {"id": id, "login": login}, "state": "closed",
    })
}

/// 按 PR 编号给出不同回复：1 → 404，2 → 未合并，3/1000+ → 已合并（作者 4242），4 → 非 JSON，
/// 5 → 作者账号已删除，6 → 403 限流，7 → 429，8 → 502，9 → 401。
async fn fake_api() -> FakeApi {
    type Shared = Arc<Mutex<Seen>>;
    async fn pull(
        State(seen): State<Shared>,
        Path((owner, name, number)): Path<(String, String, u64)>,
        headers: HeaderMap,
    ) -> axum::response::Response {
        {
            let mut s = seen.lock().unwrap();
            s.user_agent = headers
                .get("user-agent")
                .map(|v| v.to_str().unwrap().to_owned());
            s.authorization = headers
                .get("authorization")
                .map(|v| v.to_str().unwrap().to_owned());
        }
        assert_eq!((owner.as_str(), name.as_str()), ("owner", "repo"));
        match number {
            1 => (
                StatusCode::NOT_FOUND,
                axum::Json(json!({"message": "Not Found"})),
            )
                .into_response(),
            2 => axum::Json(pr_json(2, false, 4242, "amu")).into_response(),
            4 => "<html>oops</html>".into_response(),
            5 => axum::Json(json!({"number": 5, "title": "x", "merged": true, "user": null}))
                .into_response(),
            6 => (StatusCode::FORBIDDEN, "rate limited").into_response(),
            7 => (StatusCode::TOO_MANY_REQUESTS, "slow down").into_response(),
            8 => (StatusCode::BAD_GATEWAY, "bad gateway").into_response(),
            9 => (StatusCode::UNAUTHORIZED, "bad credentials").into_response(),
            n => axum::Json(pr_json(n, true, 4242, "amu")).into_response(),
        }
    }
    let seen: Shared = Arc::default();
    let app = axum::Router::new()
        .route(
            "/repos/{owner}/{name}/pulls/{number}",
            axum::routing::get(pull),
        )
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    FakeApi { base, seen, server }
}

#[tokio::test]
async fn fetch_pr_maps_404_and_merged_flag() {
    let api = fake_api().await;
    let e = fetch_pr(REPO, 1, None, &api.base).await.unwrap_err();
    assert!(matches!(e, AwardError::PrNotFound), "{e:?}");

    let p = fetch_pr(REPO, 2, None, &api.base).await.unwrap();
    assert!(!p.merged);

    let p = fetch_pr(
        "Owner/Repo",
        3,
        Some("secret-token"),
        &format!("{}/", api.base),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            p.repo.as_str(),
            p.number,
            p.title.as_str(),
            p.merged,
            p.author_id,
            p.author_login.as_str()
        ),
        ("owner/repo", 3, "PR 3", true, 4242, "amu")
    );
    {
        let s = api.seen.lock().unwrap();
        assert_eq!(s.user_agent.as_deref(), Some("token-town"));
        assert_eq!(s.authorization.as_deref(), Some("Bearer secret-token"));
    }
    fetch_pr(REPO, 3, None, &api.base).await.unwrap();
    assert_eq!(api.seen.lock().unwrap().authorization, None);

    let e = fetch_pr(REPO, 4, None, &api.base).await.unwrap_err();
    assert!(matches!(e, AwardError::Github(_)), "{e:?}");
    cleanup_api(api);
}

#[tokio::test]
async fn fetch_pr_maps_failures_to_github_errors() {
    let api = fake_api().await;
    for (number, needle) in [(5, "作者"), (6, "403"), (7, "429"), (8, "502"), (9, "401")] {
        let e = fetch_pr(REPO, number, Some("secret-token"), &api.base)
            .await
            .unwrap_err();
        assert!(matches!(e, AwardError::Github(_)), "{number}: {e:?}");
        let text = e.to_string();
        assert!(text.contains(needle), "{number}: {text}");
        assert!(!text.contains("secret-token"), "{text}");
    }
    let e = fetch_pr("not a repo", 3, None, &api.base)
        .await
        .unwrap_err();
    assert!(matches!(e, AwardError::InvalidRepo), "{e:?}");
    cleanup_api(api);

    // 连不上：端口上没有服务。
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    drop(listener);
    let e = fetch_pr(REPO, 3, None, &dead).await.unwrap_err();
    assert!(matches!(e, AwardError::Github(_)), "{e:?}");
}

fn cleanup_api(api: FakeApi) {
    drop(api);
}

// ---------- 命令行 ----------

fn cli(db_url: &str, api: &str, args: &[&str]) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_town-server"));
    cmd.args(args)
        .env("TOWN_DATABASE_URL", db_url)
        .env("TOWN_GITHUB_API_BASE", api)
        .env("TOWN_CONTRIB_REPO", "Owner/Repo")
        .env("TOWN_GITHUB_TOKEN", "secret-token")
        .env_remove("TOWN_GITHUB_CLIENT_ID")
        .env_remove("TOWN_GITHUB_CLIENT_SECRET");
    cmd
}

struct Run {
    ok: bool,
    stdout: String,
    stderr: String,
}

async fn run(mut cmd: tokio::process::Command) -> Run {
    let out = cmd.output().await.unwrap();
    Run {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn cli_awards_once_and_rejects_bad_input() {
    let (env, _, pid) = ready().await;
    let api = fake_api().await;

    for bad in [
        vec!["award"],
        vec!["award", "abc", "10", "--admin", OPERATOR],
        vec!["award", "0", "10", "--admin", OPERATOR],
        vec!["award", "-3", "10", "--admin", OPERATOR],
        vec![
            "award",
            "99999999999999999999999",
            "10",
            "--admin",
            OPERATOR,
        ],
        vec!["award", "1000", "0", "--admin", OPERATOR],
        vec!["award", "1000", "-5", "--admin", OPERATOR],
        vec!["award", "1000", "100001", "--admin", OPERATOR],
        vec![
            "award",
            "1000",
            "99999999999999999999999",
            "--admin",
            OPERATOR,
        ],
        vec!["award", "1000", "10"],
        vec!["award", "1000", "10", "--admin"],
        vec!["award", "1000", "10", "--admin", OPERATOR, "--bogus", "x"],
        vec!["award", "1000", "10", "extra", "--admin", OPERATOR],
    ] {
        let r = run(cli(&env.db_url, &api.base, &bad)).await;
        assert!(!r.ok, "{bad:?}");
        assert!(r.stderr.contains("用法"), "{bad:?}: {}", r.stderr);
        assert!(!r.stderr.contains("panicked"), "{}", r.stderr);
    }

    // 两个进程同时发同一个 PR：只付一次。
    let args = [
        "award",
        "1000",
        "30",
        "--admin",
        OPERATOR,
        "--reason",
        "首张图",
    ];
    let (a, b) = tokio::join!(
        run(cli(&env.db_url, &api.base, &args)),
        run(cli(&env.db_url, &api.base, &args))
    );
    assert!(
        a.ok != b.ok,
        "{}\n{}\n{}\n{}",
        a.stdout,
        a.stderr,
        b.stdout,
        b.stderr
    );
    let (won, lost) = if a.ok { (a, b) } else { (b, a) };
    assert!(
        won.stdout
            .contains("已给 阿木 发放 30 币，余额 130（处置记录 #"),
        "{}",
        won.stdout
    );
    assert!(lost.stderr.contains("已经发过奖"), "{}", lost.stderr);
    assert_eq!(balance(&env, pid).await, 130);

    for (number, needle) in [("1", "找不到"), ("2", "还没有合并"), ("6", "403")] {
        let r = run(cli(
            &env.db_url,
            &api.base,
            &["award", number, "5", "--admin", OPERATOR],
        ))
        .await;
        assert!(!r.ok);
        assert!(r.stderr.contains(needle), "{number}: {}", r.stderr);
    }
    let r = run(cli(
        &env.db_url,
        &api.base,
        &["award", "1001", "5", "--admin", "nobody"],
    ))
    .await;
    assert!(!r.ok);
    assert!(r.stderr.contains("operator"), "{}", r.stderr);

    // 令牌从不出现在输出里。
    let r = run(cli(
        &env.db_url,
        &api.base,
        &["award", "8", "5", "--admin", OPERATOR],
    ))
    .await;
    assert!(!r.ok);
    assert!(!r.stderr.contains("secret-token") && !r.stdout.contains("secret-token"));
    assert_eq!(balance(&env, pid).await, 130);
    assert_eq!(counts(&env).await.2, 1);

    let mut bad_repo = cli(
        &env.db_url,
        &api.base,
        &["award", "1000", "5", "--admin", OPERATOR],
    );
    bad_repo.env("TOWN_CONTRIB_REPO", "../../etc");
    let r = run(bad_repo).await;
    assert!(!r.ok);
    assert!(r.stderr.contains("owner/name"), "{}", r.stderr);

    drop(api);
    cleanup(env).await;
}
