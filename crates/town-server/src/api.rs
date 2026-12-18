//! /api/v1 路由。所有读写都要求登录；写入身份只取自会话，不信任客户端提交的主人或余额。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use serde_json::{Value, json};
use town_core::island::Action;
use town_core::{Kind, RULES_VERSION};

use crate::AppState;
use crate::auth::{self, Player};
use crate::commands::{self, load_island};
use crate::content::{EventRow, content_text, render_events};
use crate::error::ApiResult;

const PAGE_ISLANDS: i64 = 20;
const PAGE_EVENTS: i64 = 50;
const PAGE_INVENTORY: i64 = 50;
const PAGE_GUESTBOOK: i64 = 50;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/invites/redeem", post(redeem))
        .route("/api/v1/logout", post(logout))
        .route("/api/v1/me", get(me))
        .route("/api/v1/inventory", get(inventory))
        .route("/api/v1/islands", get(list_islands))
        .route("/api/v1/islands/{id}", get(get_island))
        .route("/api/v1/islands/{id}/events", get(island_events))
        .route("/api/v1/islands/{id}/guestbook", get(guestbook))
        .route("/api/v1/islands/{id}/preview", post(preview))
        .route("/api/v1/commands", post(command))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "rulesVersion": RULES_VERSION }))
}

#[derive(Deserialize)]
struct RedeemBody {
    code: String,
    nickname: String,
}

async fn redeem(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<RedeemBody>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let (player, cookie) = auth::redeem(&state, &body.code, &body.nickname).await?;
    let me = me_json(&state, &player).await?;
    Ok((jar.add(cookie), Json(me)))
}

async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> ApiResult<(CookieJar, Json<Value>)> {
    Ok((
        auth::logout(&state, jar).await?,
        Json(json!({ "ok": true })),
    ))
}

async fn me_json(state: &AppState, player: &Player) -> ApiResult<Value> {
    let member: Option<(i32, i64, Option<i32>)> = sqlx::query_as(
        "SELECT m.balance, i.id, m.last_claim_day FROM memberships m
         JOIN islands i ON i.world_id = m.world_id AND i.owner_id = m.player_id
         WHERE m.world_id = $1 AND m.player_id = $2",
    )
    .bind(state.world_id)
    .bind(player.id)
    .fetch_optional(&state.pool)
    .await?;
    let (epoch, now): (i64, i64) = sqlx::query_as(
        "SELECT floor(extract(epoch from epoch))::BIGINT, floor(extract(epoch from now()))::BIGINT
         FROM worlds WHERE id = $1",
    )
    .bind(state.world_id)
    .fetch_one(&state.pool)
    .await?;
    let today = town_core::world_day(epoch, now);
    Ok(json!({
        "player": { "id": player.id, "nickname": player.nickname },
        "worldDay": today,
        "member": member.map(|(balance, island_id, last_claim)| json!({
            "balance": balance,
            "islandId": island_id,
            "dailyClaimable": town_core::trade::claim_daily(balance as u32, last_claim.map(i64::from), today).is_ok(),
        })),
    }))
}

async fn me(State(state): State<AppState>, jar: CookieJar) -> ApiResult<Json<Value>> {
    let player = auth::current(&state, &jar).await?;
    Ok(Json(me_json(&state, &player).await?))
}

/// 购买编号、店名、商品名、图标、单价、卖家昵称、卖家岛、成交时间。
type InventoryRow = (i64, String, String, String, i32, String, i64, String);

/// 背包：本人在本世界买到的纪念品，最新的在前，最多 50 件。内容是成交时的快照。
async fn inventory(State(state): State<AppState>, jar: CookieJar) -> ApiResult<Json<Value>> {
    let player = auth::current(&state, &jar).await?;
    let rows: Vec<InventoryRow> = sqlx::query_as(
        "SELECT pu.id, pu.shop_name, pu.product_name, pu.icon, pu.unit_price, s.nickname, pu.seller_island_id,
                to_char(pu.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM purchases pu JOIN players s ON s.id = pu.seller_id
         WHERE pu.world_id = $1 AND pu.buyer_id = $2 ORDER BY pu.id DESC LIMIT $3",
    )
    .bind(state.world_id)
    .bind(player.id)
    .bind(PAGE_INVENTORY)
    .fetch_all(&state.pool)
    .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(id, shop, product, icon, price, seller, island, at)| {
            json!({
                "purchaseId": id,
                "shopName": shop,
                "productName": product,
                "icon": icon,
                "price": price,
                "sellerNickname": seller,
                "sellerIslandId": island,
                "boughtAt": at,
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

#[derive(Deserialize)]
struct Cursor {
    after: Option<i64>,
}

/// 世界目录：按岛编号游标分页，每页 20。
async fn list_islands(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<Cursor>,
) -> ApiResult<Json<Value>> {
    auth::current(&state, &jar).await?;
    let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT i.id, p.nickname, b.name FROM islands i
         JOIN players p ON p.id = i.owner_id
         LEFT JOIN buildings b ON b.island_id = i.id AND b.kind = 'shop'
         WHERE i.world_id = $1 AND i.id > $2 ORDER BY i.id LIMIT $3",
    )
    .bind(state.world_id)
    .bind(q.after.unwrap_or(0))
    .bind(PAGE_ISLANDS)
    .fetch_all(&state.pool)
    .await?;
    let next = (rows.len() as i64 == PAGE_ISLANDS)
        .then(|| rows.last().map(|r| r.0))
        .flatten();
    let islands: Vec<Value> = rows
        .into_iter()
        .map(|(id, owner, shop)| json!({ "id": id, "ownerNickname": owner, "shopName": shop }))
        .collect();
    Ok(Json(json!({ "islands": islands, "next": next })))
}

async fn get_island(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let player = auth::current(&state, &jar).await?;
    let mut conn = state.pool.acquire().await?;
    let island = load_island(&mut conn, state.world_id, id, false).await?;
    let owner: String = sqlx::query_scalar("SELECT nickname FROM players WHERE id = $1")
        .bind(island.owner_id)
        .fetch_one(&mut *conn)
        .await?;
    let terrain: Vec<String> = island
        .state
        .terrain
        .to_text()
        .lines()
        .map(str::to_owned)
        .collect();
    let shop = island.state.shop().map(|b| {
        json!({
            "name": b.name, "x": b.x, "y": b.y, "listing": island.state.listing,
            "listingId": island.listing_row.map(|r| r.0),
            "listingVersion": island.listing_row.map(|r| r.1),
        })
    });
    Ok(Json(json!({
        "id": island.id,
        "owner": { "id": island.owner_id, "nickname": owner },
        "isOwner": island.owner_id == player.id,
        "version": island.version,
        "terrain": terrain,
        "buildings": island.state.buildings,
        "shop": shop,
        "prices": { "home": Kind::Home.cost(), "tree": Kind::Tree.cost(), "shop": Kind::Shop.cost(), "restockUnit": town_core::RESTOCK_UNIT_COST },
    })))
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(rename = "afterSeq")]
    after_seq: Option<i64>,
}

/// 岛史：按序号分页，每页最多 50 项。
async fn island_events(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(q): Query<EventsQuery>,
) -> ApiResult<Json<Value>> {
    auth::current(&state, &jar).await?;
    let mut conn = state.pool.acquire().await?;
    load_island(&mut conn, state.world_id, id, false).await?;
    let rows: Vec<EventRow> = sqlx::query_as(
        "SELECT e.seq, to_char(e.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), p.nickname, e.payload
         FROM events e JOIN players p ON p.id = e.actor_id
         WHERE e.island_id = $1 AND e.seq > $2 ORDER BY e.seq LIMIT $3",
    )
    .bind(id)
    .bind(q.after_seq.unwrap_or(0))
    .bind(PAGE_EVENTS)
    .fetch_all(&mut *conn)
    .await?;
    let events = render_events(&mut conn, state.world_id, rows).await?;
    Ok(Json(json!({ "events": events })))
}

#[derive(Deserialize)]
struct GuestbookQuery {
    before: Option<i64>,
}

/// 留言编号、作者昵称、状态、正文、写下时间。
type GuestbookRow = (i64, String, String, String, String);

/// 签名簿：本岛留言，新到旧，按留言编号游标分页，每页最多 50 条。被隐藏的只给占位符。
async fn guestbook(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(q): Query<GuestbookQuery>,
) -> ApiResult<Json<Value>> {
    auth::current(&state, &jar).await?;
    let island: Option<i64> =
        sqlx::query_scalar("SELECT id FROM islands WHERE id = $1 AND world_id = $2")
            .bind(id)
            .bind(state.world_id)
            .fetch_optional(&state.pool)
            .await?;
    island.ok_or_else(crate::error::ApiError::island_not_found)?;
    let rows: Vec<GuestbookRow> = sqlx::query_as(
        "SELECT c.id, p.nickname, c.status, c.body,
                to_char(c.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM content c JOIN players p ON p.id = c.author_id
         WHERE c.island_id = $1 AND c.kind = 'message' AND ($2::BIGINT IS NULL OR c.id < $2)
         ORDER BY c.id DESC LIMIT $3",
    )
    .bind(id)
    .bind(q.before)
    .bind(PAGE_GUESTBOOK)
    .fetch_all(&state.pool)
    .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(id, author, status, body, at)| {
            json!({
                "id": id,
                "author": author,
                "text": content_text(&status, &body),
                "hidden": status != "visible",
                "createdAt": at,
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

#[derive(Deserialize)]
struct PreviewBody {
    actions: Vec<Action>,
}

async fn preview(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(body): Json<PreviewBody>,
) -> ApiResult<Json<Value>> {
    let player = auth::current(&state, &jar).await?;
    Ok(Json(
        commands::preview(&state.pool, state.world_id, &player, id, &body.actions).await?,
    ))
}

async fn command(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let player = auth::current(&state, &jar).await?;
    let key = headers.get("Idempotency-Key").and_then(|v| v.to_str().ok());
    Ok(Json(commands::execute(&state, &player, key, body).await?))
}
