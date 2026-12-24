//! 岛上奇观：开关、提交提案与预演、正文清理、确认建成与读取。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PROPOSALS: &str = "/api/v1/proposals";
/// 草稿正文里不会出现在任何错误信息中的片段长度。
const FRAGMENT: usize = 16;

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

async fn propose(env: &Env, auth: &str, body: Value) -> Reply {
    call_auth(&env.app, Method::POST, PROPOSALS, auth, None, Some(body)).await
}

async fn propose_ok(env: &Env, auth: &str, body: Value) -> i64 {
    let r = propose(env, auth, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["id"].as_i64().unwrap()
}

/// `pieces` 块、高 `h` 的图集：每块中间一个 4 × 4 的实心方块，`extra` 给某个像素另上色。
fn atlas(pieces: u32, h: u32, extra: Option<(u32, u32, [u8; 3])>) -> Vec<u8> {
    let width = pieces * 32;
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..width {
            let color = match extra {
                Some((ex, ey, c)) if (ex, ey) == (x, y) => Some(c),
                _ => ((10..14).contains(&(x % 32)) && (10..14).contains(&y))
                    .then_some(town_assets::PALETTE[0]),
            };
            match color {
                Some([r, g, b]) => rgba.extend([r, g, b, 255]),
                None => rgba.extend([0; 4]),
            }
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&rgba).unwrap();
    writer.finish().unwrap();
    out
}

fn atlas_b64(pieces: u32, h: u32) -> String {
    STANDARD.encode(atlas(pieces, h, None))
}

/// 一件两种块、高 48 的奇观提案。
fn wonder(island: &Value, cells: Value) -> Value {
    json!({
        "kind": "wonder", "islandId": island, "title": "长城", "description": "一段墙",
        "model": "test-model", "pieces": 2, "pieceHeight": 48,
        "content": atlas_b64(2, 48), "cells": cells, "replaces": null,
    })
}

fn two_cells() -> Value {
    json!([[6, 9, 0], [7, 9, 1]])
}

/// 入驻、结算，返回（会话, 岛编号）。
async fn resident(env: &Env, nickname: &str) -> (String, Value) {
    let cookie = join(env, nickname).await;
    let r = settle(env, &cookie, "first-settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let island = me(env, &cookie).await["member"]["islandId"].clone();
    (cookie, island)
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

async fn read(env: &Env, cookie: Option<&str>, auth: Option<&str>, uri: &str) -> Value {
    let r = match auth {
        Some(auth) => call_auth(&env.app, Method::GET, uri, auth, None, None).await,
        None => call(&env.app, Method::GET, uri, cookie, None, None).await,
    };
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

async fn expire(env: &Env, id: i64) {
    sqlx::query("UPDATE proposals SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();
}

/// 直接写一行奇观（绕过提案与确认）。
async fn insert_wonder(env: &Env, island: &Value, title: &str, cells: Value, removed: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO wonders (world_id, island_id, author_id, title, description, model,
                              pieces, piece_height, cells, removed_at)
         SELECT world_id, id, owner_id, $2, '', '', 1, 48, $3, CASE WHEN $4 THEN now() END
         FROM islands WHERE id = $1 RETURNING id",
    )
    .bind(island.as_i64().unwrap())
    .bind(title)
    .bind(cells)
    .bind(removed)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

/// 冻结岛主（直接写处置记录与标记，不走后台接口）。
async fn freeze(env: &Env, island: &Value) {
    town_server::admin::create_admin(&env.pool, "ops", town_server::admin::Role::Operator)
        .await
        .unwrap();
    sqlx::query(
        "WITH a AS (
             INSERT INTO admin_actions (admin_id, world_id, action, target_player_id, reason,
                                        payload, idempotency_key, payload_hash)
             SELECT u.id, i.world_id, 'freeze', i.owner_id, '测试', '{}', 'freeze-1', '\\x00'
             FROM admin_users u, islands i WHERE i.id = $1
             RETURNING id, world_id, target_player_id
         )
         INSERT INTO member_flags (world_id, player_id, frozen, reason, admin_action_id)
         SELECT world_id, target_player_id, true, '测试', id FROM a",
    )
    .bind(island.as_i64().unwrap())
    .execute(&env.pool)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn proposal_is_refused_while_switch_is_off() {
    let env = setup().await;
    let (a, island) = resident(&env, "阿橘").await;
    let (_, auth) = token(&env, &a, "propose").await;
    let r = propose(&env, &auth, wonder(&island, two_cells())).await;
    assert_err(&r, StatusCode::FORBIDDEN, "WONDERS_CLOSED");
    assert_eq!(proposal_count(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn valid_proposal_returns_preview_without_content() {
    let env = setup_wonders().await;
    let (a, island) = resident(&env, "阿橘").await;
    let (_, auth) = token(&env, &a, "propose").await;

    let mut body = wonder(&island, two_cells());
    body["title"] = json!("  长城 ");
    let r = propose(&env, &auth, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let id = r.body["id"].as_i64().unwrap();
    let stored = stored_payload(&env, id).await;
    let content = stored["content"].as_str().unwrap().to_owned();
    let bytes = STANDARD.decode(&content).unwrap().len();
    assert_eq!(
        r.body["preview"],
        json!({"cells": 2, "pieces": 2, "bytes": bytes, "replacesTitle": null})
    );
    assert!(!r.body.to_string().contains(&content[..FRAGMENT]));
    assert_eq!(stored["title"], "长城");
    assert_eq!(stored["replaces"], Value::Null);

    // 岛主会话看得到正文（网页预览），字段名与网页一致。
    let list = read(&env, Some(&a), None, PROPOSALS).await;
    let item = &list["items"][0];
    assert_eq!(item["kind"], "wonder");
    assert_eq!(item["payload"], stored);
    for key in [
        "islandId",
        "title",
        "description",
        "model",
        "pieces",
        "pieceHeight",
        "content",
        "cells",
    ] {
        assert!(!item["payload"][key].is_null(), "{key}: {item}");
    }
    // AI 凭据读这条提案看不到正文。
    let seen = read(&env, None, Some(&auth), &format!("{PROPOSALS}/{id}")).await;
    assert_eq!(seen["payload"]["title"], "长城");
    assert!(seen["payload"].get("content").is_none(), "{seen}");

    // description、model、replaces 可省。
    let mut body = wonder(&island, two_cells());
    for key in ["description", "model", "replaces"] {
        body.as_object_mut().unwrap().remove(key);
    }
    let id = propose_ok(&env, &auth, body).await;
    let stored = stored_payload(&env, id).await;
    assert_eq!(
        (&stored["description"], &stored["model"]),
        (&json!(""), &json!(""))
    );
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn invalid_image_and_text_are_rejected() {
    let env = setup_wonders().await;
    let (a, island) = resident(&env, "阿橘").await;
    let (_, auth) = token(&env, &a, "propose").await;

    let mut body = wonder(&island, two_cells());
    body["content"] = json!(STANDARD.encode(atlas(2, 48, Some((3, 3, [0x12, 0x34, 0x56])))));
    let r = propose(&env, &auth, body).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "INVALID_WONDER");
    assert_eq!(r.body["report"]["passed"], false, "{}", r.body);
    assert_eq!(r.body["report"]["kind"], "wonder");

    for (key, value) in [
        ("title", "长".repeat(25)),
        ("title", "  ".to_owned()),
        ("title", "a\u{7}b".to_owned()),
        ("description", "字".repeat(161)),
        ("model", "m".repeat(41)),
        ("model", "a\nb".to_owned()),
    ] {
        let mut body = wonder(&island, two_cells());
        body[key] = json!(value);
        let r = propose(&env, &auth, body).await;
        assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "INVALID_TEXT");
    }

    // 格式错误的提示是固定文字，不回显内容。
    let mut body = wonder(&island, two_cells());
    body["content"] = json!(987_654_321);
    let r = propose(&env, &auth, body).await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    assert!(!r.body.to_string().contains("987654321"), "{}", r.body);
    assert_eq!(proposal_count(&env).await, 0);

    // 上限本身可以。
    let mut body = wonder(&island, two_cells());
    body["title"] = json!("长".repeat(24));
    body["description"] = json!(format!("{}\n{}", "字".repeat(80), "字".repeat(79)));
    body["model"] = json!("m".repeat(40));
    propose_ok(&env, &auth, body).await;
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn base64_with_newlines_is_accepted_and_data_url_prefix_is_refused() {
    let env = setup_wonders().await;
    let (a, island) = resident(&env, "阿橘").await;
    let (_, auth) = token(&env, &a, "propose").await;
    let content = atlas_b64(2, 48);

    let wrapped = content
        .trim_end_matches('=')
        .as_bytes()
        .chunks(20)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n");
    let mut body = wonder(&island, two_cells());
    body["content"] = json!(format!("  {wrapped}\n"));
    let id = propose_ok(&env, &auth, body).await;
    let stored = stored_payload(&env, id).await;
    let clean = stored["content"].as_str().unwrap();
    assert!(!clean.contains(['\r', '\n', ' ']));
    STANDARD.decode(clean).unwrap();

    for (sent, hint) in [
        (format!("data:image/png;base64,{content}"), "data:"),
        (format!("{content}@@"), "base64"),
    ] {
        let mut body = wonder(&island, two_cells());
        body["content"] = json!(sent);
        let r = propose(&env, &auth, body).await;
        assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "INVALID_WONDER");
        let text = r.body.to_string();
        assert!(r.body["message"].as_str().unwrap().contains(hint), "{text}");
        for piece in content.as_bytes().windows(FRAGMENT) {
            assert!(
                !text.contains(std::str::from_utf8(piece).unwrap()),
                "{text}"
            );
        }
    }
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn occupied_sea_and_foreign_island_are_refused_at_submit() {
    let env = setup_wonders().await;
    let (a, a_island) = resident(&env, "阿橘").await;
    let (b, _) = resident(&env, "小白").await;
    let (_, a_auth) = token(&env, &a, "propose").await;
    let (_, b_auth) = token(&env, &b, "propose").await;

    let version = island(&env, &a, &a_island).await["version"]
        .as_i64()
        .unwrap();
    let r = apply(
        &env,
        &a,
        "a-tree",
        &a_island,
        version,
        json!([{"type": "build", "kind": "tree", "x": 7, "y": 9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let r = propose(&env, &a_auth, wonder(&a_island, two_cells())).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "OCCUPIED");
    assert_eq!(r.body["index"], 1, "{}", r.body);
    let r = propose(
        &env,
        &a_auth,
        wonder(&a_island, json!([[6, 9, 0], [0, 0, 1]])),
    )
    .await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "NOT_BUILDABLE");
    assert_eq!(r.body["index"], 1, "{}", r.body);
    let r = propose(&env, &b_auth, wonder(&a_island, two_cells())).await;
    assert_err(&r, StatusCode::FORBIDDEN, "NOT_OWNER");
    let r = propose(&env, &a_auth, wonder(&json!(999_999), two_cells())).await;
    assert_err(&r, StatusCode::NOT_FOUND, "ISLAND_NOT_FOUND");

    freeze(&env, &a_island).await;
    let r = propose(&env, &a_auth, wonder(&a_island, two_cells())).await;
    assert_err(&r, StatusCode::FORBIDDEN, "ACCOUNT_FROZEN");
    assert_eq!(proposal_count(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn existing_wonders_hold_their_cells_until_replaced_or_removed() {
    let env = setup_wonders().await;
    let (a, island) = resident(&env, "阿橘").await;
    let (_, auth) = token(&env, &a, "propose").await;
    let old = insert_wonder(&env, &island, "旧城墙", json!([[7, 9, 0]]), false).await;
    let gone = insert_wonder(&env, &island, "拆掉的塔", json!([[6, 9, 0]]), true).await;

    let r = propose(&env, &auth, wonder(&island, two_cells())).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "OCCUPIED");
    assert_eq!(r.body["index"], 1, "{}", r.body);

    let mut body = wonder(&island, two_cells());
    body["replaces"] = json!(gone);
    let r = propose(&env, &auth, body).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "WONDER_NOT_FOUND");

    let mut body = wonder(&island, two_cells());
    body["replaces"] = json!(old);
    let r = propose(&env, &auth, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["preview"]["replacesTitle"], "旧城墙", "{}", r.body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn content_is_removed_when_proposal_is_rejected_expired_or_revoked() {
    let env = setup_wonders().await;
    let (a, island) = resident(&env, "阿橘").await;
    let (grant, auth) = token(&env, &a, "propose").await;
    let has_content = |p: &Value| p.get("content").is_some();
    let reject = async |id: i64| {
        call(
            &env.app,
            Method::POST,
            &format!("{PROPOSALS}/{id}/reject"),
            Some(&a),
            None,
            None,
        )
        .await
    };

    // 拒绝。
    let id = propose_ok(&env, &auth, wonder(&island, two_cells())).await;
    assert!(has_content(&stored_payload(&env, id).await));
    assert_eq!(reject(id).await.status, StatusCode::OK);
    assert!(!has_content(&stored_payload(&env, id).await));

    // 过期后本人再来处理。
    let id = propose_ok(&env, &auth, wonder(&island, two_cells())).await;
    expire(&env, id).await;
    assert_err(&reject(id).await, StatusCode::CONFLICT, "PROPOSAL_EXPIRED");
    assert!(!has_content(&stored_payload(&env, id).await));

    // 过期后没人处理：定期清理。仍待确认的不动。
    let id = propose_ok(&env, &auth, wonder(&island, two_cells())).await;
    let live = propose_ok(&env, &auth, wonder(&island, two_cells())).await;
    expire(&env, id).await;
    assert_eq!(
        town_server::purge_artifact_drafts(&env.pool).await.unwrap(),
        1
    );
    assert!(!has_content(&stored_payload(&env, id).await));
    assert!(has_content(&stored_payload(&env, live).await));

    // 撤销凭据。
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/agent-grants/{grant}/revoke"),
        Some(&a),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(!has_content(&stored_payload(&env, live).await));
    cleanup(env).await;
}

// ---------- 确认建成与读取 ----------

/// 提交，返回（提案编号, 摘要）。
async fn submit(env: &Env, auth: &str, body: Value) -> (i64, String) {
    let r = propose(env, auth, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (
        r.body["id"].as_i64().unwrap(),
        r.body["digest"].as_str().unwrap().to_owned(),
    )
}

async fn confirm(env: &Env, cookie: &str, (id, digest): &(i64, String)) -> Reply {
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

/// 提交并确认，返回确认结果。
async fn build(env: &Env, cookie: &str, auth: &str, body: Value) -> Value {
    let p = submit(env, auth, body).await;
    let r = confirm(env, cookie, &p).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["result"].clone()
}

async fn command(env: &Env, cookie: &str, key: &str, body: Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(body),
    )
    .await
}

async fn events(env: &Env, cookie: &str, island: &Value) -> Vec<Value> {
    let uri = format!("/api/v1/islands/{island}/events");
    read(env, Some(cookie), None, &uri).await["events"]
        .as_array()
        .unwrap()
        .clone()
}

async fn count(env: &Env, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&env.pool).await.unwrap()
}

async fn standing_wonders(env: &Env) -> i64 {
    count(env, "SELECT count(*) FROM wonders WHERE removed_at IS NULL").await
}

async fn status_of(env: &Env, id: i64) -> String {
    sqlx::query_scalar("SELECT status FROM proposals WHERE id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

/// 前 n 个草地格（行优先）。(6, 9) 已知是草地，取它的地形字符作样本。
fn grass(island: &Value, n: usize) -> Vec<(usize, usize)> {
    let rows: Vec<Vec<char>> = island["terrain"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().chars().collect())
        .collect();
    let mark = rows[9][6];
    (0..rows.len())
        .flat_map(|y| (0..rows[0].len()).map(move |x| (x, y)))
        .filter(|&(x, y)| rows[y][x] == mark)
        .take(n)
        .collect()
}

/// 一件只占一格的奇观。
fn single(island: &Value, (x, y): (usize, usize)) -> Value {
    let mut body = wonder(island, json!([[x, y, 0]]));
    body["pieces"] = json!(1);
    body["content"] = json!(atlas_b64(1, 48));
    body
}

/// 取图集（响应体不是 JSON，不能走 `call`）。
async fn fetch_atlas(
    env: &Env,
    id: &Value,
    cookie: Option<&str>,
    if_none_match: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder().uri(format!("/api/v1/wonders/{id}/atlas.png"));
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    if let Some(tag) = if_none_match {
        req = req.header(header::IF_NONE_MATCH, tag);
    }
    let res = env
        .app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, headers, bytes.to_vec())
}

/// 入驻一位岛主并发一张 propose 凭据。
async fn owner(env: &Env) -> (String, Value, String) {
    let (cookie, island) = resident(env, "阿橘").await;
    let (_, auth) = token(env, &cookie, "propose").await;
    (cookie, island, auth)
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn confirm_builds_wonder_bumps_version_and_writes_event() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let version = island(&env, &a, &id).await["version"].as_i64().unwrap();
    let balance = me(&env, &a).await["member"]["balance"].clone();
    let ledger = count(&env, "SELECT count(*) FROM ledger").await;

    let p = submit(&env, &auth, wonder(&id, two_cells())).await;
    let r = confirm(&env, &a, &p).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let result = &r.body["result"];
    let wonder_id = result["wonderId"].as_i64().unwrap();
    assert_eq!(result["version"], version + 1);
    assert_eq!(result["replaced"], Value::Null);

    let now = island(&env, &a, &id).await;
    assert_eq!(now["version"], version + 1);
    assert_eq!(
        now["wonders"],
        json!([{
            "id": wonder_id, "title": "长城", "description": "一段墙", "model": "test-model",
            "pieces": 2, "pieceHeight": 48, "cells": [[6, 9, 0], [7, 9, 1]], "state": "live",
        }])
    );
    assert_eq!(me(&env, &a).await["member"]["balance"], balance);
    assert_eq!(count(&env, "SELECT count(*) FROM ledger").await, ledger);

    let history = events(&env, &a, &id).await;
    let last = &history.last().unwrap()["payload"];
    assert_eq!(last["type"], "wonder_placed", "{last}");
    assert_eq!(last["wonder_id"], wonder_id);
    assert_eq!(last["title"], "长城");
    // 提案处理完即清掉正文。
    assert!(stored_payload(&env, p.0).await.get("content").is_none());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn confirm_succeeds_after_unrelated_version_bump() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let p = submit(&env, &auth, wonder(&id, two_cells())).await;
    let version = island(&env, &a, &id).await["version"].as_i64().unwrap();
    let r = apply(
        &env,
        &a,
        "a-tree",
        &id,
        version,
        json!([{"type": "build", "kind": "tree", "x": 8, "y": 9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = confirm(&env, &a, &p).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(standing_wonders(&env).await, 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn confirm_fails_when_a_cell_was_built_on() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let p = submit(&env, &auth, wonder(&id, two_cells())).await;
    let version = island(&env, &a, &id).await["version"].as_i64().unwrap();
    let r = apply(
        &env,
        &a,
        "a-tree",
        &id,
        version,
        json!([{"type": "build", "kind": "tree", "x": 7, "y": 9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let version = island(&env, &a, &id).await["version"].clone();
    let history = count(&env, "SELECT count(*) FROM events").await;

    let r = confirm(&env, &a, &p).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "OCCUPIED");
    assert_eq!(r.body["index"], 1, "{}", r.body);
    assert_eq!(status_of(&env, p.0).await, "failed");
    assert_eq!(island(&env, &a, &id).await["version"], version);
    assert_eq!(count(&env, "SELECT count(*) FROM events").await, history);
    // 先插入的行随保存点一起回滚。
    assert_eq!(count(&env, "SELECT count(*) FROM wonders").await, 0);
    assert_eq!(island(&env, &a, &id).await["wonders"], json!([]));
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn two_overlapping_proposals_confirmed_together_build_exactly_one() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let first = submit(&env, &auth, wonder(&id, two_cells())).await;
    let second = submit(&env, &auth, wonder(&id, json!([[7, 9, 0], [8, 9, 1]]))).await;
    let (x, y) = tokio::join!(confirm(&env, &a, &first), confirm(&env, &a, &second));
    let (won, lost) = if x.status == StatusCode::OK {
        (x, y)
    } else {
        (y, x)
    };
    assert_eq!(won.status, StatusCode::OK, "{}", won.body);
    assert_err(&lost, StatusCode::UNPROCESSABLE_ENTITY, "OCCUPIED");
    assert_eq!(standing_wonders(&env).await, 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn replaces_swaps_wonders_and_writes_two_events() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let old = build(&env, &a, &auth, wonder(&id, two_cells())).await["wonderId"].clone();
    let before = island(&env, &a, &id).await["version"].as_i64().unwrap();

    let mut body = wonder(&id, json!([[7, 9, 0], [8, 9, 1]]));
    body["title"] = json!("新城墙");
    body["replaces"] = old.clone();
    let result = build(&env, &a, &auth, body).await;
    let new = result["wonderId"].clone();
    assert_eq!(result["replaced"], old);
    assert_eq!(result["version"], before + 2);

    let now = island(&env, &a, &id).await;
    assert_eq!(now["wonders"].as_array().unwrap().len(), 1, "{now}");
    assert_eq!(now["wonders"][0]["id"], new);
    let history = events(&env, &a, &id).await;
    let tail: Vec<Value> = history[history.len() - 2..]
        .iter()
        .map(|e| {
            let p = &e["payload"];
            json!([p["type"], p["wonder_id"], p["title"]])
        })
        .collect();
    assert_eq!(
        tail,
        [
            json!(["wonder_removed", old, "长城"]),
            json!(["wonder_placed", new, "新城墙"]),
        ]
    );
    // 旧的图片立刻清掉。
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM wonders WHERE removed_at IS NOT NULL AND atlas IS NULL"
        )
        .await,
        1
    );
    let (status, ..) = fetch_atlas(&env, &old, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 回放到换掉之前：旧的那件仍列出来，状态是现在的 removed。
    let past = read(
        &env,
        Some(&a),
        None,
        &format!("/api/v1/islands/{id}?atSeq={before}"),
    )
    .await;
    assert_eq!(past["wonders"].as_array().unwrap().len(), 1, "{past}");
    assert_eq!(past["wonders"][0]["id"], old);
    assert_eq!(past["wonders"][0]["state"], "removed");
    assert_eq!(past["wonders"][0]["title"], "长城");
    assert_eq!(past["wonders"][0]["cells"], two_cells());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn replaces_unknown_or_foreign_wonder_is_not_found() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let (_, other) = resident(&env, "小白").await;
    let free = grass(&island(&env, &a, &id).await, 1)[0];
    for spoil in [
        // 已拆掉。
        "UPDATE wonders SET removed_at = now() WHERE id = $1 AND $2 > 0",
        // 不在这座岛上。
        "UPDATE wonders SET island_id = $2 WHERE id = $1",
    ] {
        let old = insert_wonder(&env, &id, "旧", json!([[7, 9, 0]]), false).await;
        let mut body = single(&id, free);
        body["replaces"] = json!(old);
        let p = submit(&env, &auth, body).await;
        sqlx::query(spoil)
            .bind(old)
            .bind(other.as_i64().unwrap())
            .execute(&env.pool)
            .await
            .unwrap();
        let r = confirm(&env, &a, &p).await;
        assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "WONDER_NOT_FOUND");
        assert_eq!(status_of(&env, p.0).await, "failed");
    }
    assert_eq!(count(&env, "SELECT count(*) FROM wonders").await, 2);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn sixth_wonder_is_refused() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let cells = grass(&island(&env, &a, &id).await, 6);
    for &at in &cells[..4] {
        build(&env, &a, &auth, single(&id, at)).await;
    }
    // 第五、六件都在只有四件时提交。
    let fifth = submit(&env, &auth, single(&id, cells[4])).await;
    let sixth = submit(&env, &auth, single(&id, cells[5])).await;
    assert_eq!(confirm(&env, &a, &fifth).await.status, StatusCode::OK);
    let r = confirm(&env, &a, &sixth).await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "WONDER_LIMIT");
    assert_eq!(standing_wonders(&env).await, 5);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn frozen_owner_cannot_confirm() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let p = submit(&env, &auth, wonder(&id, two_cells())).await;
    freeze(&env, &id).await;
    let r = confirm(&env, &a, &p).await;
    assert_err(&r, StatusCode::FORBIDDEN, "ACCOUNT_FROZEN");
    assert_eq!(standing_wonders(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn confirm_is_refused_after_switch_is_turned_off() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let p = submit(&env, &auth, wonder(&id, two_cells())).await;
    // 同一个库上重启成开关关闭的服务。
    let (pool, app) = boot(&env.db_url).await;
    let off = Env {
        db_url: env.db_url.clone(),
        pool,
        app,
    };
    let r = confirm(&off, &a, &p).await;
    assert_err(&r, StatusCode::FORBIDDEN, "WONDERS_CLOSED");
    assert_eq!(status_of(&env, p.0).await, "failed");
    assert_eq!(standing_wonders(&env).await, 0);
    off.pool.close().await;
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn place_wonder_is_refused_on_commands_endpoint() {
    let env = setup_wonders().await;
    let (a, id, _) = owner(&env).await;
    let mut body = wonder(&id, two_cells());
    body.as_object_mut().unwrap().remove("kind");
    body["type"] = json!("place_wonder");
    let r = command(&env, &a, "by-hand", body.clone()).await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    assert_eq!(r.body["message"], "奇观只能通过 AI 提案提交");
    let r = command(&env, &a, "proposal:1", body).await;
    assert_err(&r, StatusCode::BAD_REQUEST, "IDEMPOTENCY_KEY_RESERVED");
    assert_eq!(standing_wonders(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn guest_reads_wonders_and_atlas() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let p = submit(&env, &auth, wonder(&id, two_cells())).await;
    let stored = stored_payload(&env, p.0).await;
    let png = STANDARD
        .decode(stored["content"].as_str().unwrap())
        .unwrap();
    let r = confirm(&env, &a, &p).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let wonder_id = r.body["result"]["wonderId"].clone();

    let seen = read(&env, None, None, &format!("/api/v1/islands/{id}")).await;
    assert_eq!(seen["wonders"][0]["id"], wonder_id, "{seen}");

    let tag = format!("\"w{wonder_id}\"");
    let (status, headers, body) = fetch_atlas(&env, &wonder_id, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
    assert_eq!(headers[header::ETAG], tag.as_str());
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(body, png);

    for sent in [tag.clone(), format!("\"x\", W/{tag}")] {
        let (status, headers, body) = fetch_atlas(&env, &wonder_id, None, Some(&sent)).await;
        assert_eq!(status, StatusCode::NOT_MODIFIED, "{sent}");
        assert_eq!(headers[header::ETAG], tag.as_str());
        assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
        assert!(body.is_empty());
    }
    let (status, ..) = fetch_atlas(&env, &wonder_id, Some(&a), Some("\"w0\"")).await;
    assert_eq!(status, StatusCode::OK);

    // 不存在、不在本世界、图片已删。
    let (status, _, body) = fetch_atlas(&env, &json!(999_999), None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["code"], "WONDER_NOT_FOUND");
    sqlx::query(
        "WITH w AS (INSERT INTO worlds (name, map_seed) VALUES ('别处', 1) RETURNING id)
         UPDATE wonders SET world_id = w.id FROM w",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let (status, ..) = fetch_atlas(&env, &wonder_id, None, Some(&tag)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    sqlx::query("UPDATE wonders w SET world_id = i.world_id, atlas = NULL FROM islands i WHERE i.id = w.island_id")
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, ..) = fetch_atlas(&env, &wonder_id, None, Some(&tag)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn hidden_wonder_masks_texts_and_gives_reason_to_owner_only() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let (b, _) = resident(&env, "小白").await;
    let wonder_id = build(&env, &a, &auth, wonder(&id, two_cells())).await["wonderId"].clone();
    sqlx::query("UPDATE wonders SET hidden_at = now(), hidden_reason = '不合适'")
        .execute(&env.pool)
        .await
        .unwrap();

    let uri = format!("/api/v1/islands/{id}");
    let mine = read(&env, Some(&a), None, &uri).await;
    let w = &mine["wonders"][0];
    assert_eq!(w["state"], "hidden", "{w}");
    for key in ["title", "description", "model"] {
        assert_eq!(w[key], "（内容已隐藏）", "{w}");
    }
    assert_eq!(w["hiddenReason"], "不合适");
    assert_eq!(w["cells"], two_cells());
    for cookie in [Some(b.as_str()), None] {
        let seen = read(&env, cookie, None, &uri).await;
        assert_eq!(seen["wonders"][0]["state"], "hidden");
        assert!(seen["wonders"][0].get("hiddenReason").is_none(), "{seen}");
        assert!(!seen.to_string().contains("长城"), "{seen}");
    }
    let history = events(&env, &b, &id).await;
    assert_eq!(
        history.last().unwrap()["payload"]["title"],
        "（内容已隐藏）"
    );
    let (status, ..) = fetch_atlas(&env, &wonder_id, Some(&a), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let tag = format!("\"w{wonder_id}\"");
    let (status, ..) = fetch_atlas(&env, &wonder_id, None, Some(&tag)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 下架过又拆掉的：回放里是 removed，文字仍不公开。
    sqlx::query("UPDATE wonders SET removed_at = now()")
        .execute(&env.pool)
        .await
        .unwrap();
    // 只是拆除（没下架）的，缓存校验同样 404。
    for sql in [
        "UPDATE wonders SET hidden_at = NULL",
        "UPDATE wonders SET hidden_at = now()",
    ] {
        let (status, ..) = fetch_atlas(&env, &wonder_id, None, Some(&tag)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        sqlx::query(sql).execute(&env.pool).await.unwrap();
    }
    let version = mine["version"].as_i64().unwrap();
    let past = read(&env, Some(&b), None, &format!("{uri}?atSeq={version}")).await;
    assert_eq!(past["wonders"][0]["state"], "removed", "{past}");
    assert!(!past.to_string().contains("长城"), "{past}");
    assert!(past["wonders"][0].get("hiddenReason").is_none(), "{past}");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn building_moving_and_river_on_wonder_cells_are_refused_and_paving_is_allowed() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let r = apply(
        &env,
        &a,
        "a-tree",
        &id,
        island(&env, &a, &id).await["version"].as_i64().unwrap(),
        json!([{"type": "build", "kind": "tree", "x": 8, "y": 9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    build(&env, &a, &auth, wonder(&id, two_cells())).await;
    let version = island(&env, &a, &id).await["version"].as_i64().unwrap();

    let r = apply(
        &env,
        &a,
        "on-wonder",
        &id,
        version,
        json!([{"type": "build", "kind": "tree", "x": 6, "y": 9}]),
    )
    .await;
    assert_err(&r, StatusCode::UNPROCESSABLE_ENTITY, "OCCUPIED");

    let redesign = |edit: Value| json!({"type": "redesign", "islandId": id, "expectedVersion": version, "edit": edit});
    for (key, edit) in [
        (
            "move",
            json!({"type": "move", "x": 8, "y": 9, "to": [7, 9]}),
        ),
        ("river", json!({"type": "river", "tiles": [[6, 9]]})),
    ] {
        let r = command(&env, &a, key, redesign(edit)).await;
        assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    }
    let r = command(
        &env,
        &a,
        "pave",
        redesign(json!({"type": "pave", "surface": "stone", "tiles": [[6, 9]]})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn replay_lists_wonders_as_of_seq() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let before = island(&env, &a, &id).await["version"].as_i64().unwrap();
    let wonder_id = build(&env, &a, &auth, wonder(&id, two_cells())).await["wonderId"].clone();
    let at = async |n: i64| {
        let uri = format!("/api/v1/islands/{id}?atSeq={n}");
        read(&env, Some(&a), None, &uri).await["wonders"].clone()
    };
    assert_eq!(at(before).await, json!([]));
    let after = at(before + 1).await;
    assert_eq!(after[0]["id"], wonder_id, "{after}");
    assert_eq!(after[0]["state"], "live");
    assert_eq!(after[0]["cells"], two_cells());
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn island_json_carries_no_image_data() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let p = submit(&env, &auth, wonder(&id, two_cells())).await;
    let content = stored_payload(&env, p.0).await["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(confirm(&env, &a, &p).await.status, StatusCode::OK);
    let seen = read(&env, None, Some(&auth), &format!("/api/v1/islands/{id}")).await;
    assert_eq!(seen["wonders"][0]["state"], "live", "{seen}");
    let text = seen.to_string();
    assert!(!text.contains(&content[..40]), "{text}");
    for key in ["content", "atlas"] {
        assert!(!text.contains(&format!("\"{key}\":")), "{text}");
    }
    cleanup(env).await;
}

// ---------- 拆除、举报与图片保留 ----------

const AUTO_HIDDEN: &str = "多人举报，等待运营处理";

async fn remove(env: &Env, cookie: &str, key: &str, island: &Value, wonder: &Value) -> Reply {
    let body = json!({"type": "remove_wonder", "islandId": island, "wonderId": wonder});
    command(env, cookie, key, body).await
}

async fn report(env: &Env, cookie: &str, key: &str, wonder: &Value) -> Reply {
    let body = json!({"type": "report_wonder", "wonderId": wonder});
    command(env, cookie, key, body).await
}

async fn report_ok(env: &Env, cookie: &str, key: &str, wonder: &Value) {
    let r = report(env, cookie, key, wonder).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body, json!({"reported": true}));
}

/// 岛主建好一件两格奇观，返回（会话, 岛编号, 凭据, 奇观编号）。
async fn built(env: &Env) -> (String, Value, String, Value) {
    let (a, id, auth) = owner(env).await;
    let wonder_id = build(env, &a, &auth, wonder(&id, two_cells())).await["wonderId"].clone();
    (a, id, auth, wonder_id)
}

async fn neighbours<const N: usize>(env: &Env) -> [String; N] {
    let mut cookies = Vec::new();
    for i in 0..N {
        cookies.push(resident(env, &format!("邻居{i}")).await.0);
    }
    cookies.try_into().unwrap()
}

/// （图集还在, 已拆除, 距删除图片的秒数, 已下架）。
async fn stored(env: &Env, wonder: &Value) -> (bool, bool, Option<i64>, bool) {
    sqlx::query_as(
        "SELECT atlas IS NOT NULL, removed_at IS NOT NULL,
                extract(epoch FROM purge_after - now())::BIGINT, hidden_at IS NOT NULL
         FROM wonders WHERE id = $1",
    )
    .bind(wonder.as_i64().unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

fn assert_kept_seven_days(row: (bool, bool, Option<i64>, bool)) {
    const HOUR: i64 = 3600;
    assert!(row.0 && row.1, "{row:?}");
    let left = row.2.expect("应有删除时间");
    assert!((167 * HOUR..=169 * HOUR).contains(&left), "{row:?}");
}

async fn report_count(env: &Env) -> i64 {
    count(env, "SELECT count(*) FROM wonder_reports").await
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn owner_removes_unreported_wonder_and_image_is_deleted_at_once() {
    let env = setup_wonders().await;
    let (a, id, _, wonder_id) = built(&env).await;
    let version = island(&env, &a, &id).await["version"].as_i64().unwrap();

    let r = remove(&env, &a, "rm", &id, &wonder_id).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body, json!({"version": version + 1}));
    // 同一个键重发返回原结果。
    assert_eq!(remove(&env, &a, "rm", &id, &wonder_id).await.body, r.body);

    let (status, ..) = fetch_atlas(&env, &wonder_id, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(stored(&env, &wonder_id).await, (false, true, None, false));
    let now = island(&env, &a, &id).await;
    assert_eq!(now["version"], version + 1);
    assert_eq!(now["wonders"], json!([]));
    let history = events(&env, &a, &id).await;
    let last = &history.last().unwrap()["payload"];
    assert_eq!(last["type"], "wonder_removed", "{last}");
    assert_eq!(last["wonder_id"], wonder_id);

    let uri = format!("/api/v1/islands/{id}?atSeq={version}");
    let past = read(&env, Some(&a), None, &uri).await;
    assert_eq!(past["wonders"][0]["id"], wonder_id, "{past}");
    assert_eq!(past["wonders"][0]["state"], "removed");

    // 已经拆掉的、不存在的。
    for (key, target) in [("again", wonder_id.clone()), ("none", json!(999_999))] {
        let r = remove(&env, &a, key, &id, &target).await;
        assert_err(&r, StatusCode::NOT_FOUND, "WONDER_NOT_FOUND");
    }
    let r = apply(
        &env,
        &a,
        "rebuild",
        &id,
        version + 1,
        json!([
            {"type": "build", "kind": "tree", "x": 6, "y": 9},
            {"type": "build", "kind": "tree", "x": 7, "y": 9},
        ]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn removing_a_reported_wonder_keeps_image_for_seven_days_then_purges() {
    let env = setup_wonders().await;
    let (a, id, _, wonder_id) = built(&env).await;
    let [b] = neighbours(&env).await;
    report_ok(&env, &b, "r", &wonder_id).await;
    let r = remove(&env, &a, "rm", &id, &wonder_id).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let (status, ..) = fetch_atlas(&env, &wonder_id, Some(&a), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_kept_seven_days(stored(&env, &wonder_id).await);
    assert_eq!(town_server::purge_wonders(&env.pool).await.unwrap(), 0);

    sqlx::query("UPDATE wonders SET purge_after = now() - interval '1 second'")
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(town_server::purge_wonders(&env.pool).await.unwrap(), 1);
    assert!(!stored(&env, &wonder_id).await.0);
    assert_eq!(town_server::purge_wonders(&env.pool).await.unwrap(), 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn hidden_or_reviewed_wonder_keeps_image_after_removal() {
    let env = setup_wonders().await;
    let (a, id, auth) = owner(&env).await;
    let cells = grass(&island(&env, &a, &id).await, 2);
    for (i, sql) in [
        "UPDATE wonders SET hidden_at = now() WHERE id = $1",
        "UPDATE wonders SET reviewed_at = now() WHERE id = $1",
    ]
    .into_iter()
    .enumerate()
    {
        let wonder_id = build(&env, &a, &auth, single(&id, cells[i])).await["wonderId"].clone();
        sqlx::query(sql)
            .bind(wonder_id.as_i64().unwrap())
            .execute(&env.pool)
            .await
            .unwrap();
        let r = remove(&env, &a, &format!("rm-{i}"), &id, &wonder_id).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        assert_kept_seven_days(stored(&env, &wonder_id).await);
    }
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn replacing_a_reported_wonder_keeps_its_image() {
    let env = setup_wonders().await;
    let (a, id, auth, old) = built(&env).await;
    let [b] = neighbours(&env).await;
    report_ok(&env, &b, "r", &old).await;
    let mut body = wonder(&id, two_cells());
    body["replaces"] = old.clone();
    build(&env, &a, &auth, body).await;
    assert_kept_seven_days(stored(&env, &old).await);
    let (status, ..) = fetch_atlas(&env, &old, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn non_owner_cannot_remove() {
    let env = setup_wonders().await;
    let (_, id, _, wonder_id) = built(&env).await;
    let (b, other) = resident(&env, "小白").await;
    let r = remove(&env, &b, "rm", &id, &wonder_id).await;
    assert_err(&r, StatusCode::FORBIDDEN, "NOT_OWNER");
    // 拿自己的岛编号套别人的奇观。
    let r = remove(&env, &b, "rm-own", &other, &wonder_id).await;
    assert_err(&r, StatusCode::NOT_FOUND, "WONDER_NOT_FOUND");
    assert_eq!(standing_wonders(&env).await, 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn frozen_owner_cannot_remove() {
    let env = setup_wonders().await;
    let (a, id, _, wonder_id) = built(&env).await;
    freeze(&env, &id).await;
    let r = remove(&env, &a, "rm", &id, &wonder_id).await;
    assert_err(&r, StatusCode::FORBIDDEN, "ACCOUNT_FROZEN");
    assert_eq!(standing_wonders(&env).await, 1);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn third_distinct_report_hides_the_wonder() {
    let env = setup_wonders().await;
    let (a, id, _, wonder_id) = built(&env).await;
    let [b, c, d, e] = neighbours(&env).await;
    let version = island(&env, &a, &id).await["version"].clone();
    let mut stream = open_stream(&env, &a).await;
    let mut buf = String::new();
    let wait = std::time::Duration::from_millis(300);
    let uri = format!("/api/v1/islands/{id}");

    report_ok(&env, &b, "b-1", &wonder_id).await;
    report_ok(&env, &c, "c-1", &wonder_id).await;
    report_ok(&env, &b, "b-2", &wonder_id).await;
    assert_eq!(report_count(&env).await, 2);
    assert_eq!(
        read(&env, None, None, &uri).await["wonders"][0]["state"],
        "live"
    );
    assert_eq!(next_event(&mut stream, &mut buf, wait).await, None);

    report_ok(&env, &d, "d-1", &wonder_id).await;
    let (name, data) = next_event(&mut stream, &mut buf, wait).await.unwrap();
    assert_eq!(name, "island");
    assert_eq!(data, json!({"islandId": id, "version": version}));
    let seen = read(&env, None, None, &uri).await;
    assert_eq!(seen["version"], version);
    let w = &seen["wonders"][0];
    assert_eq!(w["state"], "hidden", "{w}");
    for key in ["title", "description", "model"] {
        assert_eq!(w[key], "（内容已隐藏）", "{w}");
    }
    let (status, ..) = fetch_atlas(&env, &wonder_id, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mine = read(&env, Some(&a), None, &uri).await;
    assert_eq!(mine["wonders"][0]["hiddenReason"], AUTO_HIDDEN, "{mine}");

    // 已下架的再被举报：只计数，不再通知。
    report_ok(&env, &e, "e-1", &wonder_id).await;
    assert_eq!(report_count(&env).await, 4);
    assert_eq!(next_event(&mut stream, &mut buf, wait).await, None);

    // 下架过的拆掉后图片保留。
    let r = remove(&env, &a, "rm", &id, &wonder_id).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_kept_seven_days(stored(&env, &wonder_id).await);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn reviewed_wonder_is_not_hidden_again() {
    let env = setup_wonders().await;
    let (_, _, _, wonder_id) = built(&env).await;
    sqlx::query("UPDATE wonders SET reviewed_at = now()")
        .execute(&env.pool)
        .await
        .unwrap();
    let [b, c, d] = neighbours(&env).await;
    for cookie in [&b, &c, &d] {
        report_ok(&env, cookie, "r", &wonder_id).await;
    }
    assert_eq!(report_count(&env).await, 3);
    assert!(!stored(&env, &wonder_id).await.3);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn author_cannot_report_own_wonder() {
    let env = setup_wonders().await;
    let (a, _, _, wonder_id) = built(&env).await;
    let r = report(&env, &a, "r", &wonder_id).await;
    assert_err(&r, StatusCode::BAD_REQUEST, "BAD_REQUEST");
    assert_eq!(r.body["message"], "不能举报自己的奇观");
    assert_eq!(report_count(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn removed_or_unknown_wonder_cannot_be_reported() {
    let env = setup_wonders().await;
    let (a, id, _, wonder_id) = built(&env).await;
    let [b] = neighbours(&env).await;
    let r = report(&env, &b, "none", &json!(999_999)).await;
    assert_err(&r, StatusCode::NOT_FOUND, "WONDER_NOT_FOUND");
    let r = remove(&env, &a, "rm", &id, &wonder_id).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = report(&env, &b, "gone", &wonder_id).await;
    assert_err(&r, StatusCode::NOT_FOUND, "WONDER_NOT_FOUND");
    assert_eq!(report_count(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn guest_cannot_report() {
    let env = setup_wonders().await;
    let (_, _, _, wonder_id) = built(&env).await;
    let r = call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        None,
        Some("r"),
        Some(json!({"type": "report_wonder", "wonderId": wonder_id})),
    )
    .await;
    assert_err(&r, StatusCode::UNAUTHORIZED, "UNAUTHORIZED");
    assert_eq!(report_count(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn agent_token_cannot_remove_or_report() {
    let env = setup_wonders().await;
    let (_, id, auth, wonder_id) = built(&env).await;
    // 别人的凭据：按会话本可以举报。
    let (b, _) = resident(&env, "小白").await;
    let (_, other) = token(&env, &b, "propose").await;
    for (auth, body) in [
        (
            &auth,
            json!({"type": "remove_wonder", "islandId": id, "wonderId": wonder_id}),
        ),
        (
            &other,
            json!({"type": "report_wonder", "wonderId": wonder_id}),
        ),
    ] {
        let r = call_auth(
            &env.app,
            Method::POST,
            "/api/v1/commands",
            auth,
            Some("k"),
            Some(body),
        )
        .await;
        assert!(
            matches!(r.status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN),
            "{} {}",
            r.status,
            r.body
        );
    }
    assert_eq!(standing_wonders(&env).await, 1);
    assert_eq!(report_count(&env).await, 0);
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn simultaneous_third_and_fourth_reports_hide_once() {
    let env = setup_wonders().await;
    let (a, _, _, wonder_id) = built(&env).await;
    let [b, c, d, e] = neighbours(&env).await;
    report_ok(&env, &b, "r", &wonder_id).await;
    let mut stream = open_stream(&env, &a).await;
    let mut buf = String::new();
    // 两个并发请求里各自都可能是让人数到 3 的那一个。
    report_ok(&env, &c, "r", &wonder_id).await;
    tokio::join!(
        report_ok(&env, &d, "r", &wonder_id),
        report_ok(&env, &e, "r", &wonder_id),
    );
    assert!(stored(&env, &wonder_id).await.3);
    let wait = std::time::Duration::from_millis(300);
    assert!(next_event(&mut stream, &mut buf, wait).await.is_some());
    assert_eq!(next_event(&mut stream, &mut buf, wait).await, None);

    // 第二、三个同时到：也不能漏掉。
    sqlx::query("UPDATE wonders SET hidden_at = NULL")
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM wonder_reports")
        .execute(&env.pool)
        .await
        .unwrap();
    report_ok(&env, &b, "again", &wonder_id).await;
    tokio::join!(
        report_ok(&env, &c, "again", &wonder_id),
        report_ok(&env, &d, "again", &wonder_id),
    );
    assert!(stored(&env, &wonder_id).await.3);
    cleanup(env).await;
}

/// 等到本库里有 n 个会话在等锁。
async fn lock_waiters(env: &Env, n: i64) {
    for _ in 0..500 {
        let waiting = count(
            env,
            "SELECT count(*) FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .await;
        if waiting >= n {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("没有等到 {n} 个锁等待");
}

/// 举报先排队、拆除后排队：拆除必须看得到这条举报，图片要保留。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn report_racing_a_removal_keeps_the_image() {
    let env = setup_wonders().await;
    let (a, id, _, wonder_id) = built(&env).await;
    let [b] = neighbours(&env).await;
    let mut tx = env.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM islands WHERE id = $1 FOR UPDATE")
        .bind(id.as_i64().unwrap())
        .execute(&mut *tx)
        .await
        .unwrap();
    let (reported, removed, ()) = tokio::join!(
        report(&env, &b, "r", &wonder_id),
        async {
            lock_waiters(&env, 1).await;
            remove(&env, &a, "rm", &id, &wonder_id).await
        },
        async {
            lock_waiters(&env, 2).await;
            tx.commit().await.unwrap();
        },
    );
    assert_eq!(reported.status, StatusCode::OK, "{}", reported.body);
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);
    assert_kept_seven_days(stored(&env, &wonder_id).await);
    cleanup(env).await;
}
