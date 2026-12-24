//! 经济管理后台：T18（隔离、调整单只写新账本行、余额不为负）与冻结、登录、看板。

mod common;

use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};
use town_server::admin::{Credentials, Role, create_admin, disable_admin, reset_admin};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

async fn login_with(env: &Env, creds: &Credentials, code: &str) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/admin/v1/login",
        None,
        None,
        Some(json!({"username": creds.username, "password": creds.password, "code": code})),
    )
    .await
}

/// 新建运营账号并登录，返回 (凭据, 后台 cookie)。
async fn admin(env: &Env, name: &str, role: Role) -> (Credentials, String) {
    let creds = create_admin(&env.pool, name, role).await.unwrap();
    let r = login_with(env, &creds, &creds.code_at(now())).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["role"], role.as_str());
    (creds, r.cookie.expect("set-cookie"))
}

async fn get(env: &Env, cookie: &str, uri: &str) -> Reply {
    call(&env.app, Method::GET, uri, Some(cookie), None, None).await
}

async fn act(env: &Env, cookie: &str, key: &str, body: Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/admin/v1/actions",
        Some(cookie),
        Some(key),
        Some(body),
    )
    .await
}

fn assert_err(r: &Reply, status: StatusCode, code: &str) {
    assert_eq!(r.status, status, "{}", r.body);
    assert_eq!(r.body["code"], code, "{}", r.body);
}

async fn player_id(env: &Env, cookie: &str) -> i64 {
    me(env, cookie).await["player"]["id"].as_i64().unwrap()
}

async fn balance(env: &Env, id: i64) -> i32 {
    sqlx::query_scalar("SELECT balance FROM memberships WHERE player_id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

/// 所有后台接口：（方法, 路径, 请求体）。
fn admin_endpoints(pid: i64) -> Vec<(Method, String, Option<Value>)> {
    vec![
        (Method::GET, "/admin/v1/me".into(), None),
        (Method::GET, "/admin/v1/overview".into(), None),
        (Method::GET, "/admin/v1/members".into(), None),
        (Method::GET, format!("/admin/v1/members/{pid}"), None),
        (Method::GET, format!("/admin/v1/members/{pid}/ledger"), None),
        (Method::GET, "/admin/v1/actions".into(), None),
        (Method::GET, "/admin/v1/wonders".into(), None),
        (Method::GET, "/admin/v1/wonders/1/preview.png".into(), None),
        (
            Method::POST,
            "/admin/v1/actions".into(),
            Some(json!({"type": "takedown", "wonderId": 1, "reason": "x"})),
        ),
        (
            Method::POST,
            "/admin/v1/actions".into(),
            Some(json!({"type": "adjust", "playerId": pid, "amount": 50, "reason": "x"})),
        ),
        (
            Method::POST,
            "/admin/v1/actions".into(),
            Some(json!({"type": "freeze", "playerId": pid, "reason": "x"})),
        ),
    ]
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t18_player_session_and_agent_token_cannot_reach_admin() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    assert_eq!(settle(&env, &a, "a-settle").await.status, StatusCode::OK);
    let pid = player_id(&env, &a).await;
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/agent-grants",
        Some(&a),
        None,
        Some(json!({"scope": "propose", "label": "测试"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let token = r.body["token"].as_str().unwrap().to_owned();
    let player_token = a.split_once('=').unwrap().1.to_owned();

    // 运营账号存在且有会话，也不影响玩家凭据被拒。
    let (_, _admin_cookie) = admin(&env, "ops", Role::Operator).await;

    for (method, uri, body) in admin_endpoints(pid) {
        // 普通玩家会话
        let r = call(
            &env.app,
            method.clone(),
            &uri,
            Some(&a),
            Some("k1"),
            body.clone(),
        )
        .await;
        assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_UNAUTHORIZED");
        // MCP 凭据（Bearer），带或不带玩家会话
        for cookie in [None, Some(a.as_str())] {
            let r = call_auth(
                &env.app,
                method.clone(),
                &uri,
                &format!("Bearer {token}"),
                cookie,
                body.clone(),
            )
            .await;
            assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_UNAUTHORIZED");
        }
        // 把玩家会话令牌或 AI 令牌塞进后台 cookie 名下
        for value in [&player_token, &token] {
            let cookie = format!("town_admin={value}");
            let r = call(
                &env.app,
                method.clone(),
                &uri,
                Some(&cookie),
                Some("k2"),
                body.clone(),
            )
            .await;
            assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_UNAUTHORIZED");
        }
    }
    // 以上请求没有留下任何处置或调整。
    let actions: i64 = sqlx::query_scalar("SELECT count(*) FROM admin_actions")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(actions, 0);
    assert_eq!(balance(&env, pid).await, 100);
    // 未知后台路径是 JSON 404，不是前端页面。
    let r = get(&env, &a, "/admin/v1/nope").await;
    assert_err(&r, StatusCode::NOT_FOUND, "NOT_FOUND");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn t18_adjust_writes_new_ledger_row_and_never_goes_negative() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    assert_eq!(settle(&env, &a, "a-settle").await.status, StatusCode::OK);
    let pid = player_id(&env, &a).await;
    let (_, ops) = admin(&env, "ops", Role::Operator).await;
    let old_rows: Vec<(i64, i32, String, i32)> =
        sqlx::query_as("SELECT id, delta, reason, balance_after FROM ledger ORDER BY id")
            .fetch_all(&env.pool)
            .await
            .unwrap();

    // 补发 25
    let body = json!({"type": "adjust", "playerId": pid, "amount": 25, "reason": "补偿停服"});
    let r = act(&env, &ops, "adj-1", body.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["action"], "adjust");
    assert_eq!(r.body["admin"], "ops");
    assert_eq!(r.body["payload"]["balanceAfter"], 125);
    let action_id = r.body["id"].as_i64().unwrap();
    assert_eq!(balance(&env, pid).await, 125);
    // 同键同内容：原结果，不重复入账；同键换内容：冲突
    let again = act(&env, &ops, "adj-1", body).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.body, r.body);
    let r = act(
        &env,
        &ops,
        "adj-1",
        json!({"type": "adjust", "playerId": pid, "amount": 26, "reason": "补偿停服"}),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "IDEMPOTENCY_CONFLICT");
    assert_eq!(balance(&env, pid).await, 125);

    // 扣回超过余额：拒绝，不留记录
    let r = act(
        &env,
        &ops,
        "adj-2",
        json!({"type": "adjust", "playerId": pid, "amount": -126, "reason": "扣回"}),
    )
    .await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "BALANCE_NEGATIVE");
    // 扣到正好 0 可以
    let r = act(
        &env,
        &ops,
        "adj-3",
        json!({"type": "adjust", "playerId": pid, "amount": -125, "reason": "扣回刷币"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(balance(&env, pid).await, 0);
    // 原因必填、金额非零、目标必须是成员
    for (key, body, code) in [
        (
            "bad-1",
            json!({"type": "adjust", "playerId": pid, "amount": 5, "reason": "  "}),
            "REASON_REQUIRED",
        ),
        (
            "bad-2",
            json!({"type": "adjust", "playerId": pid, "amount": 0, "reason": "x"}),
            "INVALID_AMOUNT",
        ),
        (
            "bad-3",
            json!({"type": "adjust", "playerId": 999_999, "amount": 5, "reason": "x"}),
            "MEMBER_NOT_FOUND",
        ),
    ] {
        let r = act(&env, &ops, key, body).await;
        assert_eq!(r.body["code"], code, "{}", r.body);
    }
    // 缺 Idempotency-Key
    let r = call(
        &env.app,
        Method::POST,
        "/admin/v1/actions",
        Some(&ops),
        None,
        Some(json!({"type": "adjust", "playerId": pid, "amount": 5, "reason": "x"})),
    )
    .await;
    assert_err(&r, StatusCode::BAD_REQUEST, "IDEMPOTENCY_KEY_REQUIRED");

    // 旧账本行原样保留；新增两行 admin_adjust，各关联一条处置记录。
    let rows: Vec<(i64, i32, String, i32)> =
        sqlx::query_as("SELECT id, delta, reason, balance_after FROM ledger ORDER BY id")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(rows[..old_rows.len()], old_rows[..]);
    let new: Vec<(i32, String, i32)> = rows[old_rows.len()..]
        .iter()
        .map(|r| (r.1, r.2.clone(), r.3))
        .collect();
    assert_eq!(
        new,
        vec![
            (25, "admin_adjust".to_owned(), 125),
            (-125, "admin_adjust".to_owned(), 0)
        ]
    );
    let linked: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT admin_action_id FROM ledger WHERE reason = 'admin_adjust' ORDER BY id",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(linked[0], Some(action_id));
    assert!(linked[1].is_some());
    // 流水接口能看到，并且总币量与账本合计对得上
    let r = get(&env, &ops, &format!("/admin/v1/members/{pid}/ledger")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["entries"][0]["reason"], "admin_adjust");
    assert_eq!(r.body["entries"][0]["balanceAfter"], 0);
    let r = get(&env, &ops, "/admin/v1/overview").await;
    assert_eq!(r.body["reconciled"], true, "{}", r.body);

    // 数据库层面：账本与处置记录不能改、不能删；账本余额不能为负；调整行必须关联处置记录。
    for sql in [
        "UPDATE ledger SET delta = delta + 1",
        "DELETE FROM ledger",
        "UPDATE admin_actions SET reason = 'x'",
        "DELETE FROM admin_actions",
    ] {
        let err = sqlx::query(sql).execute(&env.pool).await;
        assert!(err.is_err(), "{sql} 应当被拒绝");
    }
    let err = sqlx::query(
        "INSERT INTO ledger (command_id, world_id, player_id, delta, reason, balance_after)
         SELECT NULL, world_id, player_id, 1, 'admin_adjust', 1 FROM memberships LIMIT 1",
    )
    .execute(&env.pool)
    .await;
    assert!(err.is_err(), "没有处置记录的调整行应当被拒绝");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn freeze_blocks_economy_but_not_browsing_or_messages() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    let b = join(&env, "小白").await;
    assert_eq!(settle(&env, &a, "a-settle").await.status, StatusCode::OK);
    assert_eq!(settle(&env, &b, "b-settle").await.status, StatusCode::OK);
    let a_id = player_id(&env, &a).await;
    let b_id = player_id(&env, &b).await;
    let a_island = me(&env, &a).await["member"]["islandId"].clone();
    let r = apply(&env, &a, "a-build", &a_island, 1, sample_actions()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let shop = island(&env, &a, &a_island).await;
    let listing_id = shop["shop"]["listingId"].clone();
    let listing_version = shop["shop"]["listingVersion"].clone();
    let buy = |key: &'static str| {
        let cookie = b.clone();
        let app = env.app.clone();
        let listing_id = listing_id.clone();
        let listing_version = listing_version.clone();
        async move {
            call(
                &app,
                Method::POST,
                "/api/v1/commands",
                Some(&cookie),
                Some(key),
                Some(json!({"type": "buy", "listingId": listing_id,
                            "expectedListingVersion": listing_version, "expectedPrice": 5})),
            )
            .await
        }
    };

    let (_, viewer) = admin(&env, "watcher", Role::Viewer).await;
    let (_, ops) = admin(&env, "ops", Role::Operator).await;
    // 只读账号能看不能处置
    assert_eq!(
        get(&env, &viewer, "/admin/v1/overview").await.status,
        StatusCode::OK
    );
    let r = act(
        &env,
        &viewer,
        "v-1",
        json!({"type": "freeze", "playerId": a_id, "reason": "x"}),
    )
    .await;
    assert_err(&r, StatusCode::FORBIDDEN, "ADMIN_FORBIDDEN");

    let r = act(
        &env,
        &ops,
        "f-1",
        json!({"type": "freeze", "playerId": a_id, "reason": "疑似刷币"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = act(
        &env,
        &ops,
        "f-2",
        json!({"type": "freeze", "playerId": a_id, "reason": "再冻一次"}),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "ALREADY_FROZEN");
    let r = get(&env, &viewer, &format!("/admin/v1/members/{a_id}")).await;
    assert_eq!(r.body["frozen"], true);
    assert_eq!(r.body["frozenReason"], "疑似刷币");

    // 被冻结者：建造、每日领取失败；别人买被冻结者的店也失败
    let r = apply(
        &env,
        &a,
        "a-build-2",
        &a_island,
        island(&env, &a, &a_island).await["version"]
            .as_i64()
            .unwrap(),
        json!([{"type":"build","kind":"tree","x":10,"y":10}]),
    )
    .await;
    assert_err(&r, StatusCode::FORBIDDEN, "ACCOUNT_FROZEN");
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(&a),
        Some("a-daily"),
        Some(json!({"type": "claim_daily"})),
    )
    .await;
    assert_err(&r, StatusCode::FORBIDDEN, "ACCOUNT_FROZEN");
    let r = buy("b-buy-1").await;
    assert_err(&r, StatusCode::FORBIDDEN, "ACCOUNT_FROZEN");
    // 浏览和留言不受影响
    assert_eq!(
        call(
            &env.app,
            Method::GET,
            "/api/v1/islands",
            Some(&a),
            None,
            None
        )
        .await
        .status,
        StatusCode::OK
    );
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(&a),
        Some("a-msg"),
        Some(json!({"type": "leave_message", "islandId": a_island, "text": "我还在"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    // 解冻后恢复
    let r = act(
        &env,
        &ops,
        "u-1",
        json!({"type": "unfreeze", "playerId": a_id, "reason": "核实无误"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = act(
        &env,
        &ops,
        "u-2",
        json!({"type": "unfreeze", "playerId": a_id, "reason": "x"}),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "NOT_FROZEN");
    let r = buy("b-buy-2").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    // 处置记录：按玩家过滤，记操作人与原因
    let r = get(&env, &viewer, &format!("/admin/v1/actions?playerId={a_id}")).await;
    let actions = r.body["actions"].as_array().unwrap();
    let kinds: Vec<&str> = actions
        .iter()
        .map(|a| a["action"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["unfreeze", "freeze"]);
    assert_eq!(actions[1]["admin"], "ops");
    assert_eq!(actions[1]["reason"], "疑似刷币");
    let r = get(&env, &viewer, &format!("/admin/v1/actions?playerId={b_id}")).await;
    assert_eq!(r.body["actions"], json!([]));

    // 看板：今天有入驻发币、建设回收、一笔成交
    let r = get(&env, &viewer, "/admin/v1/overview?days=3").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["members"], 2);
    assert_eq!(r.body["frozenMembers"], 0);
    assert_eq!(r.body["reconciled"], true);
    let today = r.body["daily"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(r.body["daily"].as_array().unwrap().len(), 3);
    assert_eq!(today["issued"], 200);
    assert_eq!(today["trades"], 1);
    assert_eq!(today["tradeVolume"], 5);
    assert_eq!(today["byReason"]["settle"], 200);
    assert_eq!(
        r.body["totalCoins"].as_i64().unwrap(),
        200 - today["sunk"].as_i64().unwrap()
    );
    // 搜索
    let r = get(&env, &viewer, "/admin/v1/members?q=%E5%B0%8F").await;
    assert_eq!(r.body["members"][0]["nickname"], "小白");
    let r = get(&env, &viewer, &format!("/admin/v1/members?q={a_id}")).await;
    assert_eq!(r.body["members"][0]["id"], a_id);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn admin_login_requires_second_factor_and_locks_out() {
    let env = setup().await;
    let creds = create_admin(&env.pool, "ops", Role::Operator)
        .await
        .unwrap();
    assert!(create_admin(&env.pool, "ops", Role::Viewer).await.is_err());
    let t = now();
    // 密码对、验证码错；验证码对、密码错
    let r = login_with(&env, &creds, "000000").await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    let wrong_pw = Credentials {
        username: creds.username.clone(),
        password: "nope".into(),
        totp_secret: creds.totp_secret.clone(),
    };
    let r = login_with(&env, &wrong_pw, &creds.code_at(t)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    // 正确登录；同一个验证码不能再用
    let code = creds.code_at(t);
    let r = login_with(&env, &creds, &code).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let cookie = r.cookie.unwrap();
    assert!(cookie.starts_with("town_admin="));
    let r = login_with(&env, &creds, &code).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    // 后台 cookie 不能用于玩家接口
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/me",
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    // 退出后会话失效
    let r = call(
        &env.app,
        Method::POST,
        "/admin/v1/logout",
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_err(
        &get(&env, &cookie, "/admin/v1/me").await,
        StatusCode::UNAUTHORIZED,
        "ADMIN_UNAUTHORIZED",
    );

    // 连续失败 5 次锁定（上面重放验证码已算 1 次），锁定期间正确凭据也不行
    for _ in 0..4 {
        let r = login_with(&env, &creds, "000000").await;
        assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    }
    let r = login_with(&env, &creds, &creds.code_at(t + 30)).await;
    assert_err(&r, StatusCode::TOO_MANY_REQUESTS, "ADMIN_LOCKED");

    // reset 解锁、换掉密码与密钥；disable 让现有会话立即失效
    let fresh = reset_admin(&env.pool, "ops").await.unwrap();
    let r = login_with(&env, &creds, &creds.code_at(t + 30)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    let r = login_with(&env, &fresh, &fresh.code_at(t)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let cookie = r.cookie.unwrap();
    assert_eq!(
        get(&env, &cookie, "/admin/v1/me").await.body["username"],
        "ops"
    );
    disable_admin(&env.pool, "ops").await.unwrap();
    assert_err(
        &get(&env, &cookie, "/admin/v1/me").await,
        StatusCode::UNAUTHORIZED,
        "ADMIN_UNAUTHORIZED",
    );
    let r = login_with(&env, &fresh, &fresh.code_at(t + 30)).await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "ADMIN_LOGIN_FAILED");
    cleanup(env).await;
}
