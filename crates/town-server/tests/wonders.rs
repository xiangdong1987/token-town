//! 岛上奇观：开关、提交提案与预演、正文清理。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use serde_json::{Value, json};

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

/// 直接写一行奇观（确认执行不在本测试范围）。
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
