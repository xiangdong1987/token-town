//! M5b 验收（服务端部分）：贡献装饰与贡献图标的存取、宽容读取新版本写下的未知贡献素材。
//!
//! 测试构建开着 town-core 的 contrib-fixtures：装饰 test-crate、已下架装饰 test-old、
//! 图标 test-star、已下架图标 test-faded。需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};

/// 入驻并返回（cookie, 岛编号）。
async fn settled(env: &Env, nickname: &str) -> (String, Value) {
    let cookie = join(env, nickname).await;
    let r = settle(env, &cookie, "settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (cookie, r.body["islandId"].clone())
}

/// 岛上所有空闲草地，按行优先。
fn free_grass(island: &Value) -> Vec<(i64, i64)> {
    let taken: Vec<(i64, i64)> = island["buildings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["x"].as_i64().unwrap(), b["y"].as_i64().unwrap()))
        .collect();
    let mut tiles = Vec::new();
    for (y, row) in island["terrain"].as_array().unwrap().iter().enumerate() {
        for (x, c) in row.as_str().unwrap().chars().enumerate() {
            let at = (x as i64, y as i64);
            if c == '.' && !taken.contains(&at) {
                tiles.push(at);
            }
        }
    }
    tiles
}

fn build(kind: &str, (x, y): (i64, i64)) -> Value {
    json!({"type": "build", "kind": kind, "x": x, "y": y})
}

async fn balance(env: &Env, cookie: &str) -> i64 {
    me(env, cookie).await["member"]["balance"].as_i64().unwrap()
}

async fn version(env: &Env, cookie: &str, id: &Value) -> i64 {
    island(env, cookie, id).await["version"].as_i64().unwrap()
}

/// 直接往库里插一行建筑（模拟新版本服务端写下的行）。
async fn insert_building(env: &Env, id: &Value, (x, y): (i64, i64), kind: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO buildings (island_id, x, y, kind, creator_id)
         SELECT id, $2, $3, $4, owner_id FROM islands WHERE id = $1 RETURNING id",
    )
    .bind(id.as_i64().unwrap())
    .bind(x as i16)
    .bind(y as i16)
    .bind(kind)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn stored_kind(env: &Env, building_id: i64) -> Option<String> {
    sqlx::query_scalar("SELECT kind FROM buildings WHERE id = $1")
        .bind(building_id)
        .fetch_optional(&env.pool)
        .await
        .unwrap()
}

async fn redesign(env: &Env, cookie: &str, key: &str, id: &Value, edit: Value) -> Reply {
    let v = version(env, cookie, id).await;
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(json!({"type": "redesign", "islandId": id, "expectedVersion": v, "edit": edit})),
    )
    .await
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn build_contrib_decor_charges_5_and_persists() {
    let env = setup().await;
    let (a, id) = settled(&env, "阿木").await;
    let before = island(&env, &a, &id).await;
    let at = free_grass(&before)[0];
    let start = balance(&env, &a).await;
    let r = apply(
        &env,
        &a,
        "crate",
        &id,
        version(&env, &a, &id).await,
        json!([build("c-test-crate", at)]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["spent"], 5);
    assert_eq!(balance(&env, &a).await, start - 5);

    let after = island(&env, &a, &id).await;
    let built: Vec<&Value> = after["buildings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| (b["x"].as_i64().unwrap(), b["y"].as_i64().unwrap()) == at)
        .collect();
    assert_eq!(built.len(), 1);
    assert_eq!(built[0]["kind"], "c-test-crate");
    let kind: String =
        sqlx::query_scalar("SELECT kind FROM buildings WHERE island_id = $1 AND x = $2 AND y = $3")
            .bind(id.as_i64().unwrap())
            .bind(at.0 as i16)
            .bind(at.1 as i16)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(kind, "c-test-crate");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn sixth_of_a_kind_and_21st_total_are_rejected() {
    let env = setup().await;
    let (a, id) = settled(&env, "阿木").await;
    let tiles = free_grass(&island(&env, &a, &id).await);
    let five: Vec<Value> = tiles[..5]
        .iter()
        .map(|&t| build("c-test-crate", t))
        .collect();
    let r = apply(
        &env,
        &a,
        "five",
        &id,
        version(&env, &a, &id).await,
        json!(five),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let start = balance(&env, &a).await;
    let r = apply(
        &env,
        &a,
        "sixth",
        &id,
        version(&env, &a, &id).await,
        json!([build("c-test-crate", tiles[5])]),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r.body);
    assert_eq!(r.body["code"], "LIMIT_REACHED", "{}", r.body);
    assert_eq!(balance(&env, &a).await, start);

    // 另一座岛：库里已有 20 件贡献装饰（含下架的与本版不认识的），第 21 件按合计上限拒绝。
    let (b, bid) = settled(&env, "小满").await;
    let tiles = free_grass(&island(&env, &b, &bid).await);
    for (i, &t) in tiles[..20].iter().enumerate() {
        let kind = match i % 3 {
            0 => "c-test-old".to_owned(),
            _ => format!("c-future-{i}"),
        };
        insert_building(&env, &bid, t, &kind).await;
    }
    let start = balance(&env, &b).await;
    let r = apply(
        &env,
        &b,
        "21st",
        &bid,
        version(&env, &b, &bid).await,
        json!([build("c-test-crate", tiles[20])]),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r.body);
    assert_eq!(r.body["code"], "CONTRIB_LIMIT_REACHED", "{}", r.body);
    assert_eq!(balance(&env, &b).await, start);
    cleanup(env).await;
}

/// 开店并上架 icon 图标的商品，返回（岛主 cookie, 岛编号）。
async fn shop_with_icon(env: &Env, nickname: &str, icon: &str) -> (String, Value) {
    let (a, id) = settled(env, nickname).await;
    let mut actions = sample_actions();
    actions[3]["icon"] = json!(icon);
    let r = apply(env, &a, "shop", &id, version(env, &a, &id).await, actions).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (a, id)
}

async fn buy(env: &Env, cookie: &str, key: &str, shop: &Value) -> Reply {
    call(
        &env.app,
        Method::POST,
        "/api/v1/commands",
        Some(cookie),
        Some(key),
        Some(json!({
            "type": "buy",
            "listingId": shop["listingId"],
            "expectedListingVersion": shop["listingVersion"],
            "expectedPrice": shop["listing"]["price"],
        })),
    )
    .await
}

async fn inventory_icons(env: &Env, cookie: &str) -> Vec<Value> {
    let r = call(
        &env.app,
        Method::GET,
        "/api/v1/inventory",
        Some(cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["icon"].clone())
        .collect()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn list_with_contrib_icon_and_buy() {
    let env = setup().await;
    let (a, id) = shop_with_icon(&env, "阿木", "c-test-star").await;
    let seller = island(&env, &a, &id).await;
    assert_eq!(seller["shop"]["listing"]["icon"], "c-test-star");
    let (b, _) = settled(&env, "小满").await;
    let r = buy(&env, &b, "buy", &seller["shop"]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(inventory_icons(&env, &b).await, [json!("c-test-star")]);
    cleanup(env).await;
}

/// 商品图标是本版不认识的贡献图标（新版本上架的）：岛照常打开、照常补货与成交，图标原样保留。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn unknown_contrib_icon_survives_reads_and_trades() {
    let env = setup().await;
    let (a, id) = shop_with_icon(&env, "阿木", "c-test-star").await;
    sqlx::query("UPDATE listings SET icon = 'c-from-future'")
        .execute(&env.pool)
        .await
        .unwrap();
    let seller = island(&env, &a, &id).await;
    assert_eq!(seller["shop"]["listing"]["icon"], "c-from-future");

    let v = seller["version"].as_i64().unwrap();
    let r = apply(
        &env,
        &a,
        "restock",
        &id,
        v,
        json!([{"type": "restock", "stock": 1}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let seller = island(&env, &a, &id).await;
    assert_eq!(seller["shop"]["listing"]["stock"], 6);

    let (b, _) = settled(&env, "小满").await;
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/islands/{id}/preview"),
        Some(&a),
        None,
        Some(json!({"actions": [{"type": "set_price", "price": 6}]})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = buy(&env, &b, "buy", &seller["shop"]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(inventory_icons(&env, &b).await, [json!("c-from-future")]);
    let icon: String = sqlx::query_scalar("SELECT icon FROM listings")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(icon, "c-from-future");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn unknown_contrib_kind_survives_other_edits() {
    let env = setup().await;
    let (a, id) = settled(&env, "阿木").await;
    let tiles = free_grass(&island(&env, &a, &id).await);
    let r = apply(
        &env,
        &a,
        "setup",
        &id,
        version(&env, &a, &id).await,
        json!([build("tree", tiles[1]), build("bench", tiles[2])]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let future = insert_building(&env, &id, tiles[0], "c-from-future").await;

    let body = island(&env, &a, &id).await;
    let shown: Vec<&Value> = body["buildings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| (b["x"].as_i64().unwrap(), b["y"].as_i64().unwrap()) == tiles[0])
        .collect();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["kind"], "c-unknown");
    // 不认识的种类不进价目表，也不能被新建。
    assert!(body["prices"].get("c-unknown").is_none());
    let r = apply(
        &env,
        &a,
        "unknown",
        &id,
        body["version"].as_i64().unwrap(),
        json!([build("c-unknown", tiles[5])]),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    let keep = || async {
        assert_eq!(
            stored_kind(&env, future).await.as_deref(),
            Some("c-from-future")
        )
    };

    // 新建一棵树
    let r = apply(
        &env,
        &a,
        "tree",
        &id,
        version(&env, &a, &id).await,
        json!([build("tree", tiles[3])]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    keep().await;
    // 搬迁另一座建筑
    let (fx, fy) = tiles[1];
    let r = redesign(
        &env,
        &a,
        "move",
        &id,
        json!({"type": "move", "x": fx, "y": fy, "to": [tiles[4].0, tiles[4].1]}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    keep().await;
    // 换色、改镇名只写设计，不碰建筑行
    let r = redesign(
        &env,
        &a,
        "rename",
        &id,
        json!({"type": "rename", "target": "town", "name": "未来镇"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    keep().await;
    // 拆除另一座建筑
    let (bx, by) = tiles[2];
    let r = redesign(
        &env,
        &a,
        "remove",
        &id,
        json!({"type": "remove", "x": bx, "y": by}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    keep().await;
    // 搬迁这座未知装饰本身：只改坐标
    let (ux, uy) = tiles[0];
    let r = redesign(
        &env,
        &a,
        "move-future",
        &id,
        json!({"type": "move", "x": ux, "y": uy, "to": [tiles[2].0, tiles[2].1]}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    keep().await;
    // 拆除它本身
    let r = redesign(
        &env,
        &a,
        "remove-future",
        &id,
        json!({"type": "remove", "x": tiles[2].0, "y": tiles[2].1}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(stored_kind(&env, future).await, None);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM buildings WHERE kind LIKE 'c-%'")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "不得写入 c-unknown");
    cleanup(env).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn prices_include_contrib_decor() {
    let env = setup().await;
    let (a, id) = settled(&env, "阿木").await;
    let body = island(&env, &a, &id).await;
    assert_eq!(body["prices"]["c-test-crate"], 5, "{}", body["prices"]);
    assert_eq!(body["prices"]["tree"], 5);
    cleanup(env).await;
}

/// 迁移只放宽：不合贡献写法的种类仍被数据库拒绝。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn kind_check_accepts_only_builtin_or_contrib_pattern() {
    let env = setup().await;
    let (a, id) = settled(&env, "阿木").await;
    let tiles = free_grass(&island(&env, &a, &id).await);
    for (i, bad) in ["c-", "c-ab", "c-Abc", "castle", "c-1abc", "c-unknown"]
        .into_iter()
        .enumerate()
    {
        let r = sqlx::query(
            "INSERT INTO buildings (island_id, x, y, kind, creator_id)
             SELECT id, $2, $3, $4, owner_id FROM islands WHERE id = $1",
        )
        .bind(id.as_i64().unwrap())
        .bind(tiles[i].0 as i16)
        .bind(tiles[i].1 as i16)
        .bind(bad)
        .execute(&env.pool)
        .await;
        assert!(r.is_err(), "{bad} 应被约束拒绝");
    }
    insert_building(&env, &id, tiles[9], "c-abc").await;
    insert_building(&env, &id, tiles[10], "lamp").await;
    cleanup(env).await;
}

async fn at_seq(env: &Env, cookie: &str, id: &Value, n: i64) -> Reply {
    call(
        &env.app,
        Method::GET,
        &format!("/api/v1/islands/{id}?atSeq={n}"),
        Some(cookie),
        None,
        None,
    )
    .await
}

fn kind_at(island: &Value, at: (i64, i64)) -> Vec<Value> {
    island["buildings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| (b["x"].as_i64().unwrap(), b["y"].as_i64().unwrap()) == at)
        .map(|b| b["kind"].clone())
        .collect()
}

/// 规格 §10「回放后仍在」：贡献装饰与贡献图标回看历史快照时照常显示。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn contrib_decor_and_icon_survive_replay() {
    let env = setup().await;
    let (a, id) = settled(&env, "阿木").await;
    let at = free_grass(&island(&env, &a, &id).await)
        .into_iter()
        .find(|&(x, y)| y != 9 || !(6..=8).contains(&x))
        .unwrap();
    let mut actions = sample_actions();
    actions[3]["icon"] = json!("c-test-star");
    actions
        .as_array_mut()
        .unwrap()
        .push(build("c-test-crate", at));
    let r = apply(&env, &a, "all", &id, version(&env, &a, &id).await, actions).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let n = version(&env, &a, &id).await;
    let r = at_seq(&env, &a, &id, n).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["readOnly"], true);
    assert_eq!(kind_at(&r.body, at), [json!("c-test-crate")]);
    assert_eq!(r.body["shop"]["listing"]["icon"], "c-test-star");
    cleanup(env).await;
}

/// 岛史里有本版不认识的贡献素材（新版本写下的，或素材被误删）：回看照常，
/// 未知装饰显示为 c-unknown，未知图标显示库里原文；库里的事件原文不变。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn unknown_contrib_in_history_replays() {
    let env = setup().await;
    let (a, id) = shop_with_icon(&env, "阿木", "c-test-star").await;
    let listed_at = version(&env, &a, &id).await;
    // 新版本上架的图标：商品行与上架事件里都是本版不认识的 c-from-future。
    sqlx::query("UPDATE listings SET icon = 'c-from-future'")
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE events SET payload = jsonb_set(payload, '{icon}', '\"c-from-future\"')
         WHERE island_id = $1 AND type = 'listed'",
    )
    .bind(id.as_i64().unwrap())
    .execute(&env.pool)
    .await
    .unwrap();
    // 新版本建的装饰：建筑行加一条 built 事件。
    let at = free_grass(&island(&env, &a, &id).await)[0];
    insert_building(&env, &id, at, "c-from-future").await;
    let payload =
        json!({"type": "built", "kind": "c-from-future", "x": at.0, "y": at.1, "name": null});
    sqlx::query(
        "INSERT INTO events (island_id, seq, world_id, command_id, type, actor_id, schema_version, payload)
         SELECT island_id, seq + 1, world_id, command_id, 'built', actor_id, schema_version, $2
         FROM events WHERE island_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(id.as_i64().unwrap())
    .bind(&payload)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE islands SET version = version + 1 WHERE id = $1")
        .bind(id.as_i64().unwrap())
        .execute(&env.pool)
        .await
        .unwrap();

    let n = version(&env, &a, &id).await;
    let r = at_seq(&env, &a, &id, n).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(kind_at(&r.body, at), [json!("c-unknown")]);
    assert_eq!(r.body["shop"]["listing"]["icon"], "c-from-future");
    // 上架那一刻的快照也一样显示原文。
    let r = at_seq(&env, &a, &id, listed_at).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["shop"]["listing"]["icon"], "c-from-future");
    assert!(kind_at(&r.body, at).is_empty());

    // 回看不写库：事件原文照旧，没有 c-unknown 或替身写进去。
    let stored: Vec<Value> =
        sqlx::query_scalar("SELECT payload FROM events WHERE island_id = $1 ORDER BY seq")
            .bind(id.as_i64().unwrap())
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(stored.last().unwrap(), &payload);
    let text = serde_json::to_string(&stored).unwrap();
    assert!(!text.contains("c-unknown"), "{text}");
    assert!(!text.contains("\"gift\""), "{text}");
    cleanup(env).await;
}
