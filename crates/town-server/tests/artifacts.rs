//! 岛上作品 P0：artifact 提案、确认发布、撤展、工作室搬迁与拆除、草稿正文清理。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};

const PROPOSALS: &str = "/api/v1/proposals";
/// 一张 1×1 RGBA PNG。
const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

fn assert_err(r: &Reply, status: StatusCode, code: &str) {
    assert_eq!(r.status, status, "{}", r.body);
    assert_eq!(r.body["code"], code, "{}", r.body);
}

async fn token(env: &Env, cookie: &str, scope: &str) -> (i64, String) {
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/agent-grants",
        Some(cookie),
        None,
        Some(json!({"scope": scope, "label": scope})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (
        r.body["id"].as_i64().unwrap(),
        format!("Bearer {}", r.body["token"].as_str().unwrap()),
    )
}

fn artifact(
    island: &Value,
    version: i64,
    revision: i64,
    title: &str,
    format: &str,
    content: &str,
) -> Value {
    json!({
        "kind": "artifact", "islandId": island, "expectedVersion": version,
        "expectedRevision": revision, "title": title, "description": "岛主的小作品",
        "format": format, "content": content,
    })
}

async fn propose(env: &Env, auth: &str, body: Value) -> Reply {
    call_auth(&env.app, Method::POST, PROPOSALS, auth, None, Some(body)).await
}

async fn propose_ok(env: &Env, auth: &str, body: Value) -> (i64, String) {
    let r = propose(env, auth, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (
        r.body["id"].as_i64().unwrap(),
        r.body["digest"].as_str().unwrap().to_owned(),
    )
}

async fn confirm(env: &Env, cookie: &str, id: i64, digest: &str) -> Reply {
    call(
        &env.app,
        Method::POST,
        &format!("{PROPOSALS}/{id}/confirm"),
        Some(cookie),
        None,
        Some(json!({ "digest": digest })),
    )
    .await
}

async fn shown(env: &Env, cookie: &str, island: &Value) -> Reply {
    call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{island}/artifact"),
        Some(cookie),
        None,
        None,
    )
    .await
}

async fn withdraw(env: &Env, cookie: &str, island: &Value, revision: i64) -> Reply {
    call(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{island}/artifact/withdraw"),
        Some(cookie),
        None,
        Some(json!({ "expectedRevision": revision })),
    )
    .await
}

async fn version(env: &Env, cookie: &str, island_id: &Value) -> i64 {
    island(env, cookie, island_id).await["version"]
        .as_i64()
        .unwrap()
}

async fn redesign(env: &Env, cookie: &str, key: &str, island_id: &Value, edit: Value) -> Reply {
    let v = version(env, cookie, island_id).await;
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(
            json!({"type": "redesign", "islandId": island_id, "expectedVersion": v, "edit": edit}),
        ),
    )
    .await
}

async fn stored_payload(env: &Env, id: i64) -> Value {
    sqlx::query_scalar("SELECT payload FROM proposals WHERE id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn proposal_count(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM proposals")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn balance(env: &Env, cookie: &str) -> i64 {
    me(env, cookie).await["member"]["balance"].as_i64().unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn artifact_publish_and_withdraw() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    let b = join(&env, "小白").await;
    for (cookie, key) in [(&a, "a-settle"), (&b, "b-settle")] {
        assert_eq!(settle(&env, cookie, key).await.status, StatusCode::OK);
    }
    let a_island = me(&env, &a).await["member"]["islandId"].clone();
    let (_, a_read) = token(&env, &a, "read").await;
    let (a_grant, a_auth) = token(&env, &a, "propose").await;
    let (_, b_auth) = token(&env, &b, "propose").await;

    // 空展位：版本 0，没有作品；no-store。
    let r = shown(&env, &b, &a_island).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body, json!({"revision": 0, "artifact": null}));
    assert_eq!(r.headers["cache-control"], "no-store");
    let r = shown(&env, &b, &json!(999_999)).await;
    assert_err(&r, StatusCode::NOT_FOUND, "ISLAND_NOT_FOUND");

    // 没有工作室：明确引导，不建提案、不扣钱。
    let v = version(&env, &a, &a_island).await;
    let r = propose(
        &env,
        &a_auth,
        artifact(&a_island, v, 0, "像素猫", "png", PNG_1X1),
    )
    .await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "STUDIO_REQUIRED");
    assert_eq!(proposal_count(&env).await, 0);
    assert_eq!(balance(&env, &a).await, 100);

    // 建好工作室后只扣建造费。
    let r = apply(
        &env,
        &a,
        "a-studio",
        &a_island,
        v,
        json!([{"type": "build", "kind": "studio", "x": 6, "y": 9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(balance(&env, &a).await, 90);
    let v = version(&env, &a, &a_island).await;

    // 预演失败一律不建提案。
    let r = propose(
        &env,
        &a_read,
        artifact(&a_island, v, 0, "像素猫", "png", PNG_1X1),
    )
    .await;
    assert_err(&r, StatusCode::FORBIDDEN, "AGENT_SCOPE");
    let r = call(
        &env.app,
        Method::POST,
        PROPOSALS,
        Some(&a),
        None,
        Some(artifact(&a_island, v, 0, "像素猫", "png", PNG_1X1)),
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_REQUIRED");
    let r = propose(
        &env,
        &b_auth,
        artifact(&a_island, v, 0, "像素猫", "png", PNG_1X1),
    )
    .await;
    assert_err(&r, StatusCode::FORBIDDEN, "NOT_OWNER");
    let r = propose(
        &env,
        &a_auth,
        artifact(&a_island, v + 1, 0, "像素猫", "png", PNG_1X1),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "STATE_CHANGED");
    let r = propose(
        &env,
        &a_auth,
        artifact(&a_island, v, 3, "像素猫", "png", PNG_1X1),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "ARTIFACT_CHANGED");
    // 伪 PNG、含标签手记、超限文件、坏标题、坏格式：安全拒绝，错误信息不回显正文。
    let secret = "SECRET-CONTENT-<b>";
    for (format, content, code) in [
        ("png", "R0lGODlhAQABAAAAACw=", "INVALID_PNG"),
        (
            "markdown",
            "# 手记\n<script>alert(1)</script>",
            "ARTIFACT_UNSAFE",
        ),
        ("markdown", secret, "ARTIFACT_UNSAFE"),
        ("html", &*"a".repeat(64 * 1024 + 1), "ARTIFACT_TOO_LARGE"),
    ] {
        let r = propose(
            &env,
            &a_auth,
            artifact(&a_island, v, 0, "作品", format, content),
        )
        .await;
        assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, code);
        assert!(!r.body.to_string().contains("SECRET"), "{}", r.body);
    }
    let r = propose(
        &env,
        &a_auth,
        artifact(&a_island, v, 0, "", "markdown", "hi"),
    )
    .await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "INVALID_TEXT");
    let mut bad = artifact(&a_island, v, 0, "作品", "gif", secret);
    let r = propose(&env, &a_auth, bad.clone()).await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    assert!(!r.body.to_string().contains("SECRET"), "{}", r.body);
    bad["format"] = json!("markdown");
    bad["author"] = json!("模型说的作者");
    let r = propose(&env, &a_auth, bad).await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    assert_eq!(proposal_count(&env).await, 0);

    // 提交一幅画：预览只有位置、大小与旧标题，返回里没有正文；AI 读提案看不到正文，本人会话可以。
    let r = propose(
        &env,
        &a_auth,
        artifact(&a_island, v, 0, " 像素猫 ", "png", PNG_1X1),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let png_bytes = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode(PNG_1X1)
            .unwrap()
            .len()
    };
    assert_eq!(
        r.body["preview"],
        json!({"x": 6, "y": 9, "bytes": png_bytes, "previousTitle": null}),
        "{}",
        r.body
    );
    assert!(!r.body.to_string().contains(PNG_1X1));
    let draft = r.body["id"].as_i64().unwrap();
    let got = call_auth(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}/{draft}"),
        &a_auth,
        None,
        None,
    )
    .await;
    assert_eq!(got.status, StatusCode::OK, "{}", got.body);
    assert_eq!(got.body["kind"], "artifact");
    assert_eq!(got.body["payload"]["title"], "像素猫");
    assert!(got.body["payload"].get("content").is_none(), "{}", got.body);
    let got = call(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}/{draft}"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_eq!(got.body["payload"]["content"], PNG_1X1, "{}", got.body);
    // B 看不到草稿，展位仍为空。
    let got = call(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}/{draft}"),
        Some(&b),
        None,
        None,
    )
    .await;
    assert_eq!(got.status, StatusCode::NOT_FOUND);
    assert_eq!(
        shown(&env, &b, &a_island).await.body,
        json!({"revision": 0, "artifact": null})
    );
    // 拒绝后仍无展品，草稿正文已清掉。
    let r = call(
        &env.app,
        Method::POST,
        &format!("{PROPOSALS}/{draft}/reject"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(stored_payload(&env, draft).await.get("content").is_none());
    assert_eq!(
        shown(&env, &b, &a_island).await.body,
        json!({"revision": 0, "artifact": null})
    );

    // 发布一篇手记：版本 0 → 1，访客看到正文与位置；不扣钱、不改岛版本、不写岛史。
    let events_before: i64 = sqlx::query_scalar("SELECT count(*) FROM events")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let note = "# 开发手记\n\n- 第一天：钓到一条鱼\n\n[源码说明](https://example.com)";
    let (id, digest) = propose_ok(
        &env,
        &a_auth,
        artifact(&a_island, v, 0, "潮汐手记", "markdown", note),
    )
    .await;
    let r = confirm(&env, &a, id, &digest).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["result"]["revision"], 1, "{}", r.body);
    assert!(!r.body.to_string().contains("第一天"), "{}", r.body);
    let r = shown(&env, &b, &a_island).await;
    assert_eq!(
        r.body,
        json!({"revision": 1, "artifact": {
            "title": "潮汐手记", "description": "岛主的小作品", "format": "markdown",
            "content": note, "x": 6, "y": 9,
        }})
    );
    // AI 读凭据也能看已公开的作品。
    let r = call_auth(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{a_island}/artifact"),
        &a_read,
        None,
        None,
    )
    .await;
    assert_eq!(r.body["revision"], 1);
    assert_eq!(balance(&env, &a).await, 90);
    assert_eq!(version(&env, &a, &a_island).await, v);
    let events_after: i64 = sqlx::query_scalar("SELECT count(*) FROM events")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(events_after, events_before);
    assert!(stored_payload(&env, id).await.get("content").is_none());
    // 重复确认不重复发布。
    let r = confirm(&env, &a, id, &digest).await;
    assert_err(&r, StatusCode::CONFLICT, "PROPOSAL_NOT_PENDING");
    assert_eq!(shown(&env, &b, &a_island).await.body["revision"], 1);

    // 两个基于版本 1 的提案：先确认的生效，后确认的失败，不覆盖新作。
    let (p1, d1) = propose_ok(
        &env,
        &a_auth,
        artifact(&a_island, v, 1, "第二版", "markdown", "第二版正文"),
    )
    .await;
    let (p2, d2) = propose_ok(
        &env,
        &a_auth,
        artifact(&a_island, v, 1, "旧提案", "html", "<p>旧</p>"),
    )
    .await;
    // 确认前旧版仍可读。
    assert_eq!(
        shown(&env, &b, &a_island).await.body["artifact"]["title"],
        "潮汐手记"
    );
    let r = confirm(&env, &a, p1, &d1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = confirm(&env, &a, p2, &d2).await;
    assert_err(&r, StatusCode::CONFLICT, "ARTIFACT_CHANGED");
    let got = call(
        &env.app,
        Method::GET,
        &format!("{PROPOSALS}/{p2}"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_eq!(got.body["status"], "failed");
    assert!(stored_payload(&env, p2).await.get("content").is_none());
    let r = shown(&env, &b, &a_island).await;
    assert_eq!(r.body["revision"], 2);
    assert_eq!(r.body["artifact"]["title"], "第二版");

    // 岛已变化：确认失败，旧展品不变。
    let (p3, d3) = propose_ok(
        &env,
        &a_auth,
        artifact(&a_island, v, 2, "第三版", "markdown", "三"),
    )
    .await;
    let r = redesign(
        &env,
        &a,
        "a-pave",
        &a_island,
        json!({"type": "pave", "surface": "stone", "tiles": [[7, 10]]}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = confirm(&env, &a, p3, &d3).await;
    assert_err(&r, StatusCode::CONFLICT, "STATE_CHANGED");
    assert_eq!(
        shown(&env, &b, &a_island).await.body["artifact"]["title"],
        "第二版"
    );
    let v = version(&env, &a, &a_island).await;

    // 凭据撤销：待确认的作品提案作废、正文清掉，不能再发布。
    let (p4, d4) = propose_ok(
        &env,
        &a_auth,
        artifact(&a_island, v, 2, "第四版", "markdown", "四"),
    )
    .await;
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/agent-grants/{a_grant}/revoke"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(stored_payload(&env, p4).await.get("content").is_none());
    let r = confirm(&env, &a, p4, &d4).await;
    assert_err(&r, StatusCode::CONFLICT, "AGENT_TOKEN_INVALID");
    assert_eq!(shown(&env, &b, &a_island).await.body["revision"], 2);
    let (_, a_auth) = token(&env, &a, "propose").await;

    // 过期：定期清理去掉正文。
    let (p5, _) = propose_ok(
        &env,
        &a_auth,
        artifact(&a_island, v, 2, "过期稿", "markdown", "五"),
    )
    .await;
    sqlx::query("UPDATE proposals SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(p5)
        .execute(&env.pool)
        .await
        .unwrap();
    assert!(town_server::purge_artifact_drafts(&env.pool).await.unwrap() >= 1);
    assert!(stored_payload(&env, p5).await.get("content").is_none());

    // 撤展：只限岛主本人会话，需当前版本。
    let r = withdraw(&env, &b, &a_island, 2).await;
    assert_err(&r, StatusCode::FORBIDDEN, "NOT_OWNER");
    let r = call_auth(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{a_island}/artifact/withdraw"),
        &a_auth,
        None,
        Some(json!({"expectedRevision": 2})),
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "AGENT_NOT_ALLOWED");
    let r = withdraw(&env, &a, &a_island, 1).await;
    assert_err(&r, StatusCode::CONFLICT, "ARTIFACT_CHANGED");
    let r = withdraw(&env, &a, &a_island, 2).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body, json!({"revision": 3, "artifact": null}));
    assert_eq!(r.headers["cache-control"], "no-store");
    assert_eq!(
        shown(&env, &b, &a_island).await.body,
        json!({"revision": 3, "artifact": null})
    );
    let r = withdraw(&env, &a, &a_island, 3).await;
    assert_err(&r, StatusCode::CONFLICT, "NO_ARTIFACT");

    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn artifact_follows_studio_and_stops_when_demolished() {
    let env = setup().await;
    let a = join(&env, "阿橘").await;
    let b = join(&env, "小白").await;
    for (cookie, key) in [(&a, "a-settle"), (&b, "b-settle")] {
        assert_eq!(settle(&env, cookie, key).await.status, StatusCode::OK);
    }
    let a_island = me(&env, &a).await["member"]["islandId"].clone();
    let (_, a_auth) = token(&env, &a, "propose").await;
    let v = version(&env, &a, &a_island).await;
    let r = apply(
        &env,
        &a,
        "a-studio",
        &a_island,
        v,
        json!([{"type": "build", "kind": "studio", "x": 6, "y": 9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let v = version(&env, &a, &a_island).await;
    let (id, digest) = propose_ok(
        &env,
        &a_auth,
        artifact(&a_island, v, 0, "像素猫", "png", PNG_1X1),
    )
    .await;
    assert_eq!(confirm(&env, &a, id, &digest).await.status, StatusCode::OK);
    let r = shown(&env, &b, &a_island).await;
    assert_eq!(r.body["artifact"]["content"], PNG_1X1);
    assert_eq!(r.body["artifact"]["format"], "png");

    // 搬迁：展位跟着工作室走，版本不变。
    let r = redesign(
        &env,
        &a,
        "a-move",
        &a_island,
        json!({"type": "move", "x": 6, "y": 9, "to": [7, 9]}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = shown(&env, &b, &a_island).await;
    assert_eq!(
        (
            r.body["artifact"]["x"].clone(),
            r.body["artifact"]["y"].clone()
        ),
        (json!(7), json!(9))
    );
    assert_eq!(r.body["revision"], 1);

    // 回放快照里没有作品字段。
    let past = call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{a_island}?atSeq=1"),
        Some(&b),
        None,
        None,
    )
    .await;
    assert!(!past.body.to_string().contains(PNG_1X1));

    // 拆掉最后一栋：立即停止展出，版本递增。
    let r = redesign(
        &env,
        &a,
        "a-remove",
        &a_island,
        json!({"type": "remove", "x": 7, "y": 9}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        shown(&env, &b, &a_island).await.body,
        json!({"revision": 2, "artifact": null})
    );

    // 重建后不会复活旧作，需重新确认发布；老提案（版本 1）也不能覆盖。
    let v = version(&env, &a, &a_island).await;
    let r = apply(
        &env,
        &a,
        "a-rebuild",
        &a_island,
        v,
        json!([{"type": "build", "kind": "studio", "x": 6, "y": 10}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        shown(&env, &b, &a_island).await.body,
        json!({"revision": 2, "artifact": null})
    );
    let v = version(&env, &a, &a_island).await;
    let r = propose(
        &env,
        &a_auth,
        artifact(&a_island, v, 1, "旧", "markdown", "旧"),
    )
    .await;
    assert_err(&r, StatusCode::CONFLICT, "ARTIFACT_CHANGED");
    let r = propose(
        &env,
        &a_auth,
        artifact(&a_island, v, 2, "新", "markdown", "新"),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["preview"]["x"], 6);
    assert_eq!(r.body["preview"]["y"], 10);
    assert_eq!(r.body["preview"]["previousTitle"], Value::Null);

    cleanup(env).await;
}
