//! 运营后台的奇观：列表、效果图、下架与恢复。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use town_server::admin::{Role, create_admin};

fn assert_err(r: &Reply, status: StatusCode, code: &str) {
    assert_eq!(r.status, status, "{}", r.body);
    assert_eq!(r.body["code"], code, "{}", r.body);
}

/// 新建运营账号并登录，返回后台 cookie。
async fn admin(env: &Env, name: &str, role: Role) -> String {
    let creds = create_admin(&env.pool, name, role).await.unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let body = json!({
        "username": creds.username, "password": creds.password, "code": creds.code_at(now),
    });
    let r = call(
        &env.app,
        Method::POST,
        "/admin/v1/login",
        None,
        None,
        Some(body),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.cookie.expect("set-cookie")
}

async fn get(env: &Env, cookie: &str, uri: &str) -> Reply {
    call(&env.app, Method::GET, uri, Some(cookie), None, None).await
}

async fn act(env: &Env, cookie: &str, key: &str, kind: &str, wonder: &Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/admin/v1/actions",
        Some(cookie),
        Some(key),
        Some(json!({"type": kind, "wonderId": wonder, "reason": format!("{kind} 原因")})),
    )
    .await
}

async fn act_ok(env: &Env, cookie: &str, key: &str, kind: &str, wonder: &Value) -> Value {
    let r = act(env, cookie, key, kind, wonder).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

/// 响应体不一定是 JSON 的 GET（图片）。
async fn raw(env: &Env, cookie: &str, uri: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let req = Request::builder()
        .uri(uri)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    let res = env.app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, headers, bytes.to_vec())
}

async fn preview(env: &Env, cookie: &str, wonder: &Value) -> (StatusCode, Vec<u8>) {
    let uri = format!("/admin/v1/wonders/{wonder}/preview.png");
    let (status, _, body) = raw(env, cookie, &uri).await;
    (status, body)
}

/// 两种块、高 48 的图集：每块中间一个 4 × 4 的实心方块。
fn atlas() -> Vec<u8> {
    let (width, height) = (64, 48);
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            if (10..14).contains(&(x % 32)) && (10..14).contains(&y) {
                let [r, g, b] = town_assets::PALETTE[0];
                rgba.extend([r, g, b, 255]);
            } else {
                rgba.extend([0; 4]);
            }
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&rgba).unwrap();
    writer.finish().unwrap();
    out
}

/// 入驻、结算，返回（会话, 岛编号）。
async fn resident(env: &Env, nickname: &str) -> (String, Value) {
    let cookie = join(env, nickname).await;
    let r = settle(env, &cookie, "first-settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let island = me(env, &cookie).await["member"]["islandId"].clone();
    (cookie, island)
}

/// 岛主经提案与确认建好一件两格奇观，返回（会话, 岛编号, 奇观编号）。
async fn built(env: &Env) -> (String, Value, Value) {
    let (cookie, island) = resident(env, "阿橘").await;
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/agent-grants",
        Some(&cookie),
        None,
        Some(json!({"scope": "propose", "label": "测试"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let auth = format!("Bearer {}", r.body["token"].as_str().unwrap());
    let body = json!({
        "kind": "wonder", "islandId": island, "title": "长城", "description": "一段墙",
        "model": "test-model", "pieces": 2, "pieceHeight": 48,
        "content": STANDARD.encode(atlas()), "cells": [[6, 9, 0], [7, 9, 1]], "replaces": null,
    });
    let p = call_auth(
        &env.app,
        Method::POST,
        "/api/v1/proposals",
        &auth,
        None,
        Some(body),
    )
    .await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.body);
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/proposals/{}/confirm", p.body["id"]),
        Some(&cookie),
        None,
        Some(json!({"digest": p.body["digest"]})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let wonder = r.body["result"]["wonderId"].clone();
    (cookie, island, wonder)
}

async fn report(env: &Env, cookie: &str, wonder: &Value) {
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some("report"),
        Some(json!({"type": "report_wonder", "wonderId": wonder})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

async fn remove(env: &Env, cookie: &str, island: &Value, wonder: &Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some("remove"),
        Some(json!({"type": "remove_wonder", "islandId": island, "wonderId": wonder})),
    )
    .await
}

async fn atlas_status(env: &Env, cookie: &str, wonder: &Value) -> StatusCode {
    raw(env, cookie, &format!("/api/v1/wonders/{wonder}/atlas.png"))
        .await
        .0
}

async fn action_count(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM admin_actions")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

/// 直接写一行奇观（不带图集），返回编号。
async fn insert_wonder(env: &Env, island: &Value, hidden: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO wonders (world_id, island_id, author_id, title, description, model,
                              pieces, piece_height, cells, hidden_at, hidden_reason)
         SELECT world_id, id, owner_id, '石堆', '', '', 1, 48, '[[1,1,0]]'::jsonb,
                CASE WHEN $2 THEN now() END, CASE WHEN $2 THEN '不合适' END
         FROM islands WHERE id = $1 RETURNING id",
    )
    .bind(island.as_i64().unwrap())
    .bind(hidden)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

/// 一页列表：（编号, nextBefore）。
async fn page(env: &Env, cookie: &str, query: &str) -> (Vec<i64>, Value) {
    let r = get(env, cookie, &format!("/admin/v1/wonders{query}")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let ids = r.body["wonders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_i64().unwrap())
        .collect();
    (ids, r.body["nextBefore"].clone())
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn operator_takes_down_and_restores_with_audit_rows() {
    let env = setup_wonders().await;
    let (a, id, wonder) = built(&env).await;
    let ops = admin(&env, "ops", Role::Operator).await;
    let author = me(&env, &a).await["player"]["id"].clone();
    let uri = format!("/admin/v1/wonders/{wonder}/preview.png");
    let version = island(&env, &a, &id).await["version"].clone();

    let done = act_ok(&env, &ops, "t1", "takedown", &wonder).await;
    assert_eq!(done["action"], "takedown");
    assert_eq!(done["playerId"], author);
    assert_eq!(done["reason"], "takedown 原因");
    let payload = json!({"wonderId": wonder, "islandId": id, "title": "长城"});
    assert_eq!(done["payload"], payload);
    // 同键重放返回原记录，不再处置。
    assert_eq!(act_ok(&env, &ops, "t1", "takedown", &wonder).await, done);

    let seen = island(&env, &a, &id).await;
    assert_eq!(seen["version"], version);
    assert_eq!(seen["wonders"][0]["state"], "hidden", "{seen}");
    assert_eq!(seen["wonders"][0]["title"], "（内容已隐藏）");
    assert_eq!(seen["wonders"][0]["hiddenReason"], "takedown 原因");
    assert_eq!(atlas_status(&env, &a, &wonder).await, StatusCode::NOT_FOUND);
    // 后台仍看得到原文和效果图。
    let listed = get(&env, &ops, "/admin/v1/wonders").await.body["wonders"][0].clone();
    assert_eq!(listed["title"], "长城", "{listed}");
    assert_eq!(listed["state"], "hidden");
    assert_eq!(listed["reviewed"], true);
    assert_eq!(listed["hiddenReason"], "takedown 原因");
    assert_eq!(raw(&env, &ops, &uri).await.0, StatusCode::OK);

    let done = act_ok(&env, &ops, "r1", "restore", &wonder).await;
    assert_eq!(done["action"], "restore");
    assert_eq!(done["playerId"], author);
    assert_eq!(done["payload"], payload);
    let seen = island(&env, &a, &id).await;
    assert_eq!(seen["wonders"][0]["state"], "live", "{seen}");
    assert_eq!(seen["wonders"][0]["title"], "长城");
    assert_eq!(seen["wonders"][0]["description"], "一段墙");
    assert_eq!(atlas_status(&env, &a, &wonder).await, StatusCode::OK);

    let log = get(&env, &ops, "/admin/v1/actions").await.body;
    let kinds: Vec<&str> = log["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["action"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["restore", "takedown"], "{log}");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn restored_wonder_is_not_auto_hidden_again() {
    let env = setup_wonders().await;
    let (a, id, wonder) = built(&env).await;
    let ops = admin(&env, "ops", Role::Operator).await;
    let mut neighbours = Vec::new();
    for i in 0..4 {
        neighbours.push(resident(&env, &format!("邻居{i}")).await.0);
    }
    for cookie in &neighbours[..3] {
        report(&env, cookie, &wonder).await;
    }
    let listed = get(&env, &ops, "/admin/v1/wonders").await.body["wonders"][0].clone();
    assert_eq!(listed["state"], "hidden", "{listed}");
    assert_eq!(listed["reviewed"], false);
    assert_eq!(listed["reports"], 3);

    act_ok(&env, &ops, "r1", "restore", &wonder).await;
    report(&env, &neighbours[3], &wonder).await;
    let seen = island(&env, &a, &id).await;
    assert_eq!(seen["wonders"][0]["state"], "live", "{seen}");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn takedown_confirms_an_auto_hidden_wonder() {
    let env = setup_wonders().await;
    let (a, id, wonder) = built(&env).await;
    let ops = admin(&env, "ops", Role::Operator).await;
    sqlx::query("UPDATE wonders SET hidden_at = now() - interval '1 day', hidden_reason = '自动'")
        .execute(&env.pool)
        .await
        .unwrap();
    act_ok(&env, &ops, "t1", "takedown", &wonder).await;
    let seen = island(&env, &a, &id).await;
    assert_eq!(
        seen["wonders"][0]["hiddenReason"], "takedown 原因",
        "{seen}"
    );
    // 下架时间保持自动隐藏时的那一刻。
    let kept: bool = sqlx::query_scalar(
        "SELECT reviewed_at IS NOT NULL AND hidden_at < now() - interval '23 hours' FROM wonders",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(kept);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn viewer_role_cannot_take_down() {
    let env = setup_wonders().await;
    let (_, _, wonder) = built(&env).await;
    let viewer = admin(&env, "look", Role::Viewer).await;
    for kind in ["takedown", "restore"] {
        let r = act(&env, &viewer, kind, kind, &wonder).await;
        assert_err(&r, StatusCode::FORBIDDEN, "ADMIN_FORBIDDEN");
    }
    assert_eq!(action_count(&env).await, 0);
    // 只读接口两种角色都能看。
    assert_eq!(page(&env, &viewer, "").await.0.len(), 1);
    assert_eq!(preview(&env, &viewer, &wonder).await.0, StatusCode::OK);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn takedown_twice_conflicts() {
    let env = setup_wonders().await;
    let (_, _, wonder) = built(&env).await;
    let ops = admin(&env, "ops", Role::Operator).await;
    act_ok(&env, &ops, "t1", "takedown", &wonder).await;
    let r = act(&env, &ops, "t2", "takedown", &wonder).await;
    assert_err(&r, StatusCode::CONFLICT, "ALREADY_HIDDEN");
    assert_eq!(action_count(&env).await, 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn restore_of_visible_wonder_conflicts() {
    let env = setup_wonders().await;
    let (a, id, wonder) = built(&env).await;
    let ops = admin(&env, "ops", Role::Operator).await;
    let r = act(&env, &ops, "r1", "restore", &wonder).await;
    assert_err(&r, StatusCode::CONFLICT, "NOT_HIDDEN");

    let unknown = json!(999_999);
    for kind in ["takedown", "restore"] {
        let r = act(&env, &ops, &format!("u-{kind}"), kind, &unknown).await;
        assert_err(&r, StatusCode::NOT_FOUND, "WONDER_NOT_FOUND");
    }
    let r = remove(&env, &a, &id, &wonder).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = act(&env, &ops, "g-restore", "restore", &wonder).await;
    assert_err(&r, StatusCode::CONFLICT, "NOT_HIDDEN");
    assert_eq!(action_count(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn list_filters_and_pages() {
    let env = setup_wonders().await;
    let (a, island) = resident(&env, "阿橘").await;
    let (b, _) = resident(&env, "小白").await;
    let ops = admin(&env, "ops", Role::Operator).await;
    let mut all = Vec::new();
    for i in 0..53 {
        all.push(insert_wonder(&env, &island, i == 1).await);
    }
    report(&env, &b, &json!(all[2])).await;
    // 已拆除、图片已清掉的也列出：标题在岛史里仍可读，运营要能处置。
    let gone = insert_wonder(&env, &island, true).await;
    sqlx::query("UPDATE wonders SET removed_at = now() WHERE id = $1")
        .bind(gone)
        .execute(&env.pool)
        .await
        .unwrap();

    all.push(gone);
    let newest_first: Vec<i64> = all.iter().rev().copied().collect();
    let (first, next) = page(&env, &ops, "").await;
    assert_eq!(first, newest_first[..50]);
    assert_eq!(next, json!(newest_first[49]));
    assert_eq!(page(&env, &ops, "?filter=all").await.0, first);
    let (rest, end) = page(&env, &ops, &format!("?filter=all&before={next}")).await;
    assert_eq!(rest, newest_first[50..]);
    assert_eq!(end, Value::Null);

    assert_eq!(page(&env, &ops, "?filter=reported").await.0, [all[2]]);
    assert_eq!(page(&env, &ops, "?filter=hidden").await.0, [gone, all[1]]);
    let r = get(&env, &ops, "/admin/v1/wonders?filter=nope").await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");

    let r = get(&env, &ops, "/admin/v1/wonders?filter=reported").await;
    let w = &r.body["wonders"][0];
    let author = me(&env, &a).await["player"]["id"].clone();
    assert_eq!(w["createdAt"].as_str().unwrap().len(), 20, "{w}");
    let mut expected = json!({
        "id": all[2], "islandId": island, "owner": {"id": author, "nickname": "阿橘"},
        "title": "石堆", "description": "", "model": "", "pieces": 1, "cells": 1,
        "reports": 1, "state": "live", "hiddenReason": null, "reviewed": false,
        "removedAt": null, "purgeAfter": null,
    });
    expected["createdAt"] = w["createdAt"].clone();
    assert_eq!(*w, expected);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn preview_png_serves_hidden_and_retained_removed_wonders_and_404s_after_purge() {
    let env = setup_wonders().await;
    let (a, id, wonder) = built(&env).await;
    let (b, _) = resident(&env, "小白").await;
    let ops = admin(&env, "ops", Role::Operator).await;
    let expected = town_assets::render_wonder(&atlas(), 2, 48, &[(6, 9, 0), (7, 9, 1)]).unwrap();

    let uri = format!("/admin/v1/wonders/{wonder}/preview.png");
    let (status, headers, body) = raw(&env, &ops, &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(body, expected);

    report(&env, &b, &wonder).await;
    act_ok(&env, &ops, "t1", "takedown", &wonder).await;
    assert_eq!(
        preview(&env, &ops, &wonder).await,
        (StatusCode::OK, expected.clone())
    );

    let r = remove(&env, &a, &id, &wonder).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        preview(&env, &ops, &wonder).await,
        (StatusCode::OK, expected)
    );
    let listed = get(&env, &ops, "/admin/v1/wonders").await.body["wonders"][0].clone();
    assert_eq!(listed["state"], "removed", "{listed}");
    assert!(listed["removedAt"].is_string(), "{listed}");
    assert!(listed["purgeAfter"].is_string(), "{listed}");

    sqlx::query("UPDATE wonders SET purge_after = now() - interval '1 second'")
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(town_server::purge_wonders(&env.pool).await.unwrap(), 1);
    for gone in [&wonder, &json!(999_999)] {
        let r = get(&env, &ops, &format!("/admin/v1/wonders/{gone}/preview.png")).await;
        assert_err(&r, StatusCode::NOT_FOUND, "WONDER_NOT_FOUND");
    }
    assert_eq!(page(&env, &ops, "").await.0, [wonder.as_i64().unwrap()]);
    cleanup(env).await;
}

/// 岛史事件和回放里这件奇观现在的标题。
async fn past_titles(env: &Env, cookie: &str, island: &Value, seq: &Value) -> (Value, Value) {
    let events = get(env, cookie, &format!("/api/v1/islands/{island}/events")).await;
    assert_eq!(events.status, StatusCode::OK, "{}", events.body);
    let placed = events.body["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["payload"]["type"] == "wonder_placed")
        .expect("wonder_placed")["payload"]["title"]
        .clone();
    let past = get(
        env,
        cookie,
        &format!("/api/v1/islands/{island}?atSeq={seq}"),
    )
    .await;
    assert_eq!(past.status, StatusCode::OK, "{}", past.body);
    (placed, past.body["wonders"][0]["title"].clone())
}

/// 拆掉之后标题在岛史和回放里还看得到，运营仍能下架和恢复。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn operator_can_hide_and_restore_a_removed_wonder() {
    let env = setup_wonders().await;
    let (a, id, wonder) = built(&env).await;
    let (b, _) = resident(&env, "小白").await;
    let ops = admin(&env, "ops", Role::Operator).await;
    let seq = island(&env, &a, &id).await["version"].clone();
    let r = remove(&env, &a, &id, &wonder).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    // 没被举报过就拆掉的：图片已删，仍在列表里。
    let before = get(&env, &ops, "/admin/v1/wonders").await.body["wonders"][0].clone();
    assert_eq!(before["id"], wonder, "{before}");
    assert_eq!(before["state"], "removed");
    assert_eq!(before["hiddenReason"], Value::Null);
    assert_eq!(before["purgeAfter"], Value::Null);
    assert_eq!(preview(&env, &ops, &wonder).await.0, StatusCode::NOT_FOUND);

    act_ok(&env, &ops, "t1", "takedown", &wonder).await;
    let hidden = json!("（内容已隐藏）");
    assert_eq!(
        past_titles(&env, &b, &id, &seq).await,
        (hidden.clone(), hidden)
    );
    let listed = get(&env, &ops, "/admin/v1/wonders?filter=hidden")
        .await
        .body["wonders"][0]
        .clone();
    assert_eq!(listed["state"], "removed", "{listed}");
    assert_eq!(listed["hiddenReason"], "takedown 原因");
    assert_eq!(listed["title"], "长城");
    // 拆除时间和图片保留期不受处置影响。
    assert_eq!(listed["removedAt"], before["removedAt"]);
    assert_eq!(listed["purgeAfter"], Value::Null);
    let r = act(&env, &ops, "t2", "takedown", &wonder).await;
    assert_err(&r, StatusCode::CONFLICT, "ALREADY_HIDDEN");
    // 玩家举报已拆除的奇观仍然是 404。
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(&b),
        Some("late-report"),
        Some(json!({"type": "report_wonder", "wonderId": wonder})),
    )
    .await;
    assert_err(&r, StatusCode::NOT_FOUND, "WONDER_NOT_FOUND");

    act_ok(&env, &ops, "r1", "restore", &wonder).await;
    assert_eq!(
        past_titles(&env, &b, &id, &seq).await,
        (json!("长城"), json!("长城"))
    );
    let untouched: bool = sqlx::query_scalar(
        "SELECT removed_at IS NOT NULL AND atlas IS NULL AND purge_after IS NULL FROM wonders",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(untouched);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn takedown_notifies_open_pages() {
    let env = setup_wonders().await;
    let (a, id, wonder) = built(&env).await;
    let ops = admin(&env, "ops", Role::Operator).await;
    let version = island(&env, &a, &id).await["version"].clone();
    let mut stream = open_stream(&env, &a).await;
    let mut buf = String::new();
    let expected = json!({"islandId": id, "version": version});
    for (key, kind) in [("t1", "takedown"), ("r1", "restore")] {
        act_ok(&env, &ops, key, kind, &wonder).await;
        let event = next_event(&mut stream, &mut buf, Duration::from_secs(5)).await;
        assert_eq!(
            event,
            Some(("island".to_owned(), expected.clone())),
            "{kind}"
        );
    }
    cleanup(env).await;
}

async fn lock_waiters(env: &Env, n: i64) {
    for _ in 0..500 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&env.pool)
        .await
        .unwrap();
        if waiting >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("没有等到 {n} 个锁等待");
}

/// 下架与拆除同时到达：两者在岛锁上排队，不死锁；先下架的图片保留，
/// 先拆除的图片照常删掉，下架仍然生效（文字隐藏）。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn takedown_racing_a_removal_is_serialized() {
    for takedown_first in [true, false] {
        let env = setup_wonders().await;
        let (a, id, wonder) = built(&env).await;
        let ops = admin(&env, "ops", Role::Operator).await;
        let mut tx = env.pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM islands WHERE id = $1 FOR UPDATE")
            .bind(id.as_i64().unwrap())
            .execute(&mut *tx)
            .await
            .unwrap();
        let (taken, removed, ()) = tokio::join!(
            async {
                if !takedown_first {
                    lock_waiters(&env, 1).await;
                }
                act(&env, &ops, "t1", "takedown", &wonder).await
            },
            async {
                if takedown_first {
                    lock_waiters(&env, 1).await;
                }
                remove(&env, &a, &id, &wonder).await
            },
            async {
                lock_waiters(&env, 2).await;
                tx.commit().await.unwrap();
            },
        );
        assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);
        let kept: bool = sqlx::query_scalar("SELECT atlas IS NOT NULL FROM wonders")
            .fetch_one(&env.pool)
            .await
            .unwrap();
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        assert_eq!(kept, takedown_first);
        cleanup(env).await;
    }
}
