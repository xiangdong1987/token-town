//! /api/v1 路由。所有读写都要求登录；写入身份只取自会话，不信任客户端提交的主人或余额。
//!
//! 每个处理函数用提取器声明调用者：[`Session`]（只收浏览器会话，默认）、[`Reader`]（AI 可读接口，
//! 会话或 Bearer）、[`agent::Proposer`]（只收 propose 范围的 Bearer，提交提案）、[`NoAgent`]（无需登录但拒绝 Bearer）。不要在处理函数里直接解析 cookie。

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use futures_util::stream::{self, Stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use town_core::contrib::DecorRef;
use town_core::island::{Action, IslandState};
use town_core::replay::{Replayed, StoredEvent, replay_stored};
use town_core::{Kind, RULES_VERSION};

use crate::accounts;
use crate::agent::{self, NoAgent, Reader, Session, Viewer};
use crate::artifacts;
use crate::auth::{self, Player};
use crate::auth_github;
use crate::commands::{self, load_island};
use crate::content::{EventRow, content_text, render_events};
use crate::error::{ApiError, ApiResult};
use crate::proposals;
use crate::wonders;
use crate::{AppState, Notice};

const PAGE_ISLANDS: i64 = 20;
const PAGE_EVENTS: i64 = 50;
const PAGE_INVENTORY: i64 = 50;
const PAGE_GUESTBOOK: i64 = 50;
const PAGE_CHRONICLE: i64 = 50;
/// 离线摘要里最多列出的事件条数。
const SUMMARY_RECENT: i64 = 5;
/// 离线摘要一次最多列出的发奖条数（旧到新）；其余关闭后下一次再列。
const SUMMARY_AWARDS: i64 = 20;
/// 实时通知的注释心跳间隔，防止代理断开空闲连接。
const STREAM_KEEP_ALIVE: Duration = Duration::from_secs(25);

pub fn routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/api/v1/health", get(health))
        .merge(crate::oauth::routes())
        // 远程 MCP：只认 Bearer，工具回调本机 /api/v1。
        .merge(crate::mcp::routes(state))
        // GitHub OAuth 是浏览器跳转，不在 /api/v1 下；未启用时两条路由都返回 404。
        .route("/auth/github/start", get(auth_github::start))
        .route("/auth/github/callback", get(auth_github::callback))
        .route("/api/v1/invites/redeem", post(redeem))
        .route("/api/v1/auth/providers", get(providers))
        .route("/api/v1/login-links/redeem", post(redeem_login_link))
        .route("/api/v1/logout", post(logout))
        .route("/api/v1/me", get(me))
        .route("/api/v1/me/summary", get(summary))
        .route("/api/v1/inventory", get(inventory))
        .route("/api/v1/chronicle", get(chronicle))
        .route("/api/v1/islands", get(list_islands))
        .route("/api/v1/islands/{id}", get(get_island))
        .route("/api/v1/islands/{id}/events", get(island_events))
        .route("/api/v1/islands/{id}/guestbook", get(guestbook))
        .route("/api/v1/islands/{id}/read", post(mark_read))
        .route("/api/v1/islands/{id}/preview", post(preview))
        .route("/api/v1/islands/{id}/artifact", get(artifacts::get))
        .route(
            "/api/v1/islands/{id}/artifact/withdraw",
            post(artifacts::withdraw),
        )
        .route("/api/v1/wonders/{id}/atlas.png", get(wonders::atlas))
        .route("/api/v1/commands", post(command))
        .route("/api/v1/stream", get(stream_events))
        .route(
            "/api/v1/agent-grants",
            get(agent::list_grants).post(agent::create_grant),
        )
        .route(
            "/api/v1/agent-grants/{id}/revoke",
            post(agent::revoke_grant),
        )
        .route(
            "/api/v1/proposals",
            get(proposals::list).post(proposals::create),
        )
        .route("/api/v1/proposals/{id}", get(proposals::get))
        .route("/api/v1/proposals/{id}/confirm", post(proposals::confirm))
        .route("/api/v1/proposals/{id}/reject", post(proposals::reject))
}

async fn health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "rulesVersion": RULES_VERSION,
        "version": crate::BUILD_VERSION,
    }))
}

#[derive(Deserialize)]
struct RedeemBody {
    code: String,
    nickname: String,
}

async fn redeem(
    State(state): State<AppState>,
    _: NoAgent,
    jar: CookieJar,
    Json(body): Json<RedeemBody>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let (player, cookie) = auth::redeem(&state, &body.code, &body.nickname).await?;
    let me = me_json(&state, &player).await?;
    Ok((jar.add(cookie), Json(me)))
}

/// 本服启用的登录方式；未登录也可查询，网页据此决定是否显示 GitHub 入口。
async fn providers(State(state): State<AppState>) -> Json<Value> {
    let github = state.github.is_some();
    Json(json!({ "github": github, "openSignup": github && state.open_signup.is_some() }))
}

#[derive(Deserialize)]
struct LoginLinkBody {
    token: String,
}

/// 兑换运营发的一次性登录链接，成功则签发会话。
async fn redeem_login_link(
    State(state): State<AppState>,
    _: NoAgent,
    jar: CookieJar,
    Json(body): Json<LoginLinkBody>,
) -> ApiResult<(CookieJar, Json<Value>)> {
    let (player, cookie) = accounts::redeem_login_link(&state.pool, &body.token).await?;
    let me = me_json(&state, &player).await?;
    Ok((jar.add(cookie), Json(me)))
}

async fn logout(
    State(state): State<AppState>,
    _: NoAgent,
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
    let github = accounts::github_login(&state.pool, player.id).await?;
    Ok(json!({
        "player": { "id": player.id, "nickname": player.nickname },
        "github": github.map(|login| json!({ "login": login })),
        "worldDay": today,
        "member": member.map(|(balance, island_id, last_claim)| json!({
            "balance": balance,
            "islandId": island_id,
            "dailyClaimable": town_core::trade::claim_daily(balance as u32, last_claim.map(i64::from), today).is_ok(),
        })),
    }))
}

async fn me(State(state): State<AppState>, Reader(caller): Reader) -> ApiResult<Json<Value>> {
    Ok(Json(me_json(&state, caller.player()).await?))
}

/// 购买编号、店名、商品名、图标、单价、卖家昵称、卖家岛、成交时间。
type InventoryRow = (i64, String, String, String, i32, String, i64, String);

/// 背包：本人在本世界买到的纪念品，最新的在前，最多 50 件。内容是成交时的快照。
async fn inventory(
    State(state): State<AppState>,
    Reader(caller): Reader,
) -> ApiResult<Json<Value>> {
    let player = caller.player();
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
    _: Viewer,
    Query(q): Query<Cursor>,
) -> ApiResult<Json<Value>> {
    let rows: Vec<IslandRow> = sqlx::query_as(
        "SELECT i.id, p.nickname, b.name, i.design->>'townName',
                (SELECT count(*) FROM buildings a WHERE a.island_id = i.id),
                l.name, l.icon, l.price, l.stock
         FROM islands i
         JOIN players p ON p.id = i.owner_id
         LEFT JOIN buildings b ON b.island_id = i.id AND b.kind = 'shop'
         LEFT JOIN listings l ON l.shop_id = b.id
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
        .map(
            |(id, owner, shop, town, buildings, item, icon, price, stock)| {
                let listing = item.map(
                    |name| json!({ "name": name, "icon": icon, "price": price, "stock": stock }),
                );
                json!({
                    "id": id, "ownerNickname": owner, "shopName": shop, "townName": town,
                    "buildings": buildings, "listing": listing,
                })
            },
        )
        .collect();
    Ok(Json(json!({ "islands": islands, "next": next })))
}

/// 岛屿列表一行：id、岛主、店名、镇名、建筑数，以及在售商品（名称、图标、价格、库存）。
type IslandRow = (
    i64,
    String,
    Option<String>,
    Option<String>,
    i64,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<i32>,
);

#[derive(Deserialize)]
struct IslandQuery {
    #[serde(rename = "atSeq")]
    at_seq: Option<i64>,
}

/// 当前岛；带 `atSeq=n` 时返回第 n 条事件之后的只读快照（由事件回放得出，不写库）。
async fn get_island(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(id): Path<i64>,
    Query(q): Query<IslandQuery>,
) -> ApiResult<Json<Value>> {
    // 游客只能看现在的岛；回看历史快照要登录
    if q.at_seq.is_some() && viewer.0.is_none() {
        return Err(ApiError::unauthorized());
    }
    let viewer_id = viewer.player_id();
    let mut conn = state.pool.acquire().await?;
    let island = load_island(&mut conn, state.world_id, id, false).await?;
    let owner: String = sqlx::query_scalar("SELECT nickname FROM players WHERE id = $1")
        .bind(island.owner_id)
        .fetch_one(&mut *conn)
        .await?;
    let Some(n) = q.at_seq else {
        let mut shop = shop_json(&island.state, island.listing_row);
        // 商品图标按库里原文给出：本版不认识的贡献图标也原样显示，不露出内存里的替身。
        if let (Some(shop), Some(icon)) = (shop.as_mut(), &island.listing_icon)
            && shop["listing"].is_object()
        {
            shop["listing"]["icon"] = json!(icon);
        }
        let is_owner = viewer_id == Some(island.owner_id);
        let wonders = wonders::list_json(&mut conn, &island.state.wonders, is_owner).await?;
        return Ok(Json(island_json(
            &island,
            &owner,
            viewer_id,
            island.version,
            &island.state,
            shop,
            wonders,
        )));
    };
    if n <= 0 || n > island.version {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "SEQ_OUT_OF_RANGE",
            "没有这个时间点",
        ));
    }
    let payloads: Vec<Value> = sqlx::query_scalar(
        "SELECT payload FROM events WHERE island_id = $1 AND seq <= $2 ORDER BY seq",
    )
    .bind(id)
    .bind(n)
    .fetch_all(&mut *conn)
    .await?;
    let events = payloads
        .into_iter()
        .map(serde_json::from_value::<StoredEvent>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL",
                "岛史数据损坏",
            )
        })?;
    // 本版不认识的贡献素材宽容读入：装饰显示为 c-unknown，图标显示库里原文。只读，不写回。
    let Replayed {
        state: mut past,
        listing_icon: past_icon,
    } = replay_stored(island.original_terrain.clone(), &events);
    // 上架事件不带描述；描述上架后不能改，取当前商品的即可。
    if let (Some(l), Some(now)) = (past.listing.as_mut(), island.state.listing.as_ref()) {
        l.description = now.description.clone();
    }
    // 快照里的商品只供查看：给出编号以便对照，版本不给（不能据此下单）。
    let listing_row = if past.listing.is_some() {
        island.listing_row.map(|(lid, _)| (lid, None::<i64>))
    } else {
        None
    };
    let mut shop = shop_json(&past, listing_row);
    if let (Some(shop), Some(icon)) = (shop.as_mut(), past_icon)
        && shop["listing"].is_object()
    {
        shop["listing"]["icon"] = json!(icon);
    }
    let is_owner = viewer_id == Some(island.owner_id);
    let wonders = wonders::list_json(&mut conn, &past.wonders, is_owner).await?;
    let mut body = island_json(&island, &owner, viewer_id, n, &past, shop, wonders);
    body["replayAtSeq"] = json!(n);
    body["readOnly"] = json!(true);
    Ok(Json(body))
}

fn shop_json<V: serde::Serialize>(
    state: &IslandState,
    listing_row: Option<(i64, V)>,
) -> Option<Value> {
    state.shop().map(|b| {
        let (listing_id, listing_version) = listing_row.unzip();
        json!({
            "name": b.name, "x": b.x, "y": b.y, "listing": state.listing,
            "listingId": listing_id,
            "listingVersion": listing_version,
        })
    })
}

fn island_json(
    island: &commands::LoadedIsland,
    owner: &str,
    viewer: Option<i64>,
    version: i64,
    state: &IslandState,
    shop: Option<Value>,
    wonders: Vec<Value>,
) -> Value {
    let terrain: Vec<String> = state.terrain.to_text().lines().map(str::to_owned).collect();
    let mut prices = json!({ "restockUnit": town_core::RESTOCK_UNIT_COST });
    let contrib = DecorRef::all().map(Kind::Contrib);
    for kind in Kind::ALL.into_iter().chain(contrib) {
        prices[kind.as_str()] = json!(kind.cost());
    }
    json!({
        "id": island.id,
        "owner": { "id": island.owner_id, "nickname": owner },
        "isOwner": viewer == Some(island.owner_id),
        "version": version,
        "townName":state.design.town_name,
        "paving":state.design.paving,
        "tones":state.design.tones,
        "renamed":if viewer == Some(island.owner_id) {json!(state.design.renamed)} else {json!({})},
        "terrain": terrain,
        "buildings": state.buildings,
        "shop": shop,
        "prices": prices,
        "wonders": wonders,
    })
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(rename = "afterSeq")]
    after_seq: Option<i64>,
}

/// 岛史：按序号分页，每页最多 50 项。
async fn island_events(
    State(state): State<AppState>,
    _: Reader,
    Path(id): Path<i64>,
    Query(q): Query<EventsQuery>,
) -> ApiResult<Json<Value>> {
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
    _: Reader,
    Path(id): Path<i64>,
    Query(q): Query<GuestbookQuery>,
) -> ApiResult<Json<Value>> {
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
    Session(player): Session,
    Path(id): Path<i64>,
    Json(body): Json<PreviewBody>,
) -> ApiResult<Json<Value>> {
    Ok(Json(
        commands::preview(&state.pool, state.world_id, &player, id, &body.actions).await?,
    ))
}

async fn command(
    State(state): State<AppState>,
    Session(player): Session,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let key = headers.get("Idempotency-Key").and_then(|v| v.to_str().ok());
    Ok(Json(commands::execute(&state, &player, key, body).await?))
}

/// 实时通知（SSE）：本世界某座岛提交后版本变化时推送 `island`，data 只有岛编号与新版本；
/// 本人的提案新建或状态变化时推送 `proposal`，data 只有提案编号与状态（别人的提案不推）。
/// 客户端据此重新拉取，不靠通知累加任何数值。订阅者落后丢了通知时推送 `resync`，客户端应全量刷新。
async fn stream_events(
    State(state): State<AppState>,
    Session(player): Session,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    // 在返回响应前订阅，之后提交的命令都能收到。
    let rx = state.events.subscribe();
    let world_id = state.world_id;
    let player_id = player.id;
    let events = stream::unfold(rx, move |mut rx| async move {
        loop {
            let event = match rx.recv().await {
                Ok(Notice::Island(c)) if c.world_id == world_id => Event::default()
                    .event("island")
                    .data(json!({ "islandId": c.island_id, "version": c.version }).to_string()),
                Ok(Notice::Proposal(p)) if p.world_id == world_id && p.player_id == player_id => {
                    Event::default().event("proposal").data(
                        json!({ "proposalId": p.proposal_id, "status": p.status }).to_string(),
                    )
                }
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => Event::default().event("resync").data("{}"),
                Err(RecvError::Closed) => return None,
            };
            return Some((Ok(event), rx));
        }
    });
    Ok(Sse::new(events).keep_alive(KeepAlive::new().interval(STREAM_KEEP_ALIVE)))
}

#[derive(Deserialize)]
struct ChronicleQuery {
    before: Option<i64>,
}

/// 事件编号、岛编号、岛主昵称、类别、发生时间、载荷、店名。
type ChronicleRow = (i64, i64, String, String, String, Value, Option<String>);

/// 世界镇志：每座岛的首次建房、首次开张、首次卖出，各最多一条。
/// 从 events 一次查询得出，按 (occurred_at, id) 倒序，以事件编号为游标，每页 50。
async fn chronicle(
    State(state): State<AppState>,
    _: Viewer,
    Query(q): Query<ChronicleQuery>,
) -> ApiResult<Json<Value>> {
    let rows: Vec<ChronicleRow> = sqlx::query_as(
        "WITH firsts AS (
             SELECT DISTINCT ON (e.island_id, k.kind) e.id, e.island_id, k.kind, e.occurred_at, e.payload
             FROM events e
             CROSS JOIN LATERAL (SELECT CASE
                 WHEN e.type = 'built' AND e.payload->>'kind' = 'home' THEN 'first_home'
                 WHEN e.type = 'shop_opened' THEN 'first_shop'
                 WHEN e.type = 'sold' THEN 'first_sale'
             END AS kind) k
             WHERE e.world_id = $1 AND k.kind IS NOT NULL
             ORDER BY e.island_id, k.kind, e.seq
         )
         SELECT f.id, f.island_id, p.nickname, f.kind,
                to_char(f.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
                f.payload, b.name
         FROM firsts f
         JOIN islands i ON i.id = f.island_id
         JOIN players p ON p.id = i.owner_id
         LEFT JOIN buildings b ON b.island_id = f.island_id AND b.kind = 'shop'
         WHERE $2::BIGINT IS NULL
            OR (f.occurred_at, f.id) < (SELECT occurred_at, id FROM events WHERE id = $2)
         ORDER BY f.occurred_at DESC, f.id DESC
         LIMIT $3",
    )
    .bind(state.world_id)
    .bind(q.before)
    .bind(PAGE_CHRONICLE)
    .fetch_all(&state.pool)
    .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(id, island_id, owner, kind, at, payload, shop)| {
            let shop = shop.unwrap_or_default();
            let text = match kind.as_str() {
                "first_home" => format!("{owner} 建了第一座住宅"),
                "first_shop" => format!("{} 开张", payload["name"].as_str().unwrap_or(&shop)),
                _ => format!(
                    "{shop} 卖出第一件：{}",
                    payload["name"].as_str().unwrap_or_default()
                ),
            };
            json!({
                "eventId": id,
                "islandId": island_id,
                "ownerNickname": owner,
                "type": kind,
                "occurredAt": at,
                "text": text,
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadBody {
    seq: i64,
    /// 摘要里列出的最后一笔发奖的账本编号；旧网页不传，发奖已读位置保持不变。
    award_cursor: Option<i64>,
}

/// 标记读到本岛第几条事件：只增不减，超过当前版本按当前版本记。天然幂等，不要幂等键。
/// 带 `awardCursor` 时同时记下发奖看到哪一笔：只增不减，且最多记到调用者自己最新的一笔
/// 发奖账本行（乱写的大数藏不住以后的奖励）。回复里的 `awardCursor` 是记下后的位置。
async fn mark_read(
    State(state): State<AppState>,
    Session(player): Session,
    Path(id): Path<i64>,
    Json(body): Json<ReadBody>,
) -> ApiResult<Json<Value>> {
    require_member(&state, player.id).await?;
    let mut tx = state.pool.begin().await?;
    let last: Option<i64> = sqlx::query_scalar(
        "INSERT INTO island_reads (player_id, island_id, last_seq)
         SELECT $1, i.id, GREATEST(0, LEAST($3, i.version)) FROM islands i
         WHERE i.id = $2 AND i.world_id = $4
         ON CONFLICT (player_id, island_id) DO UPDATE
         SET last_seq = GREATEST(island_reads.last_seq, EXCLUDED.last_seq), updated_at = now()
         RETURNING last_seq",
    )
    .bind(player.id)
    .bind(id)
    .bind(body.seq)
    .bind(state.world_id)
    .fetch_optional(&mut *tx)
    .await?;
    let last = last.ok_or_else(ApiError::island_not_found)?;
    let award_cursor = match body.award_cursor {
        Some(cursor) => mark_awards_read(&mut tx, state.world_id, player.id, cursor).await?,
        None => award_cursor(&mut tx, state.world_id, player.id).await?,
    };
    tx.commit().await?;
    Ok(Json(
        json!({ "lastSeq": last, "awardCursor": award_cursor }),
    ))
}

/// 发奖已读位置：还没有记录时为 0。
async fn award_cursor(
    conn: &mut sqlx::PgConnection,
    world_id: i64,
    player_id: i64,
) -> ApiResult<i64> {
    let cursor: Option<i64> = sqlx::query_scalar(
        "SELECT last_ledger_id FROM award_reads WHERE world_id = $1 AND player_id = $2",
    )
    .bind(world_id)
    .bind(player_id)
    .fetch_optional(conn)
    .await?;
    Ok(cursor.unwrap_or(0))
}

/// 把发奖已读位置推进到 `cursor`：只增不减，且不超过调用者自己最新的一笔发奖账本行。
async fn mark_awards_read(
    conn: &mut sqlx::PgConnection,
    world_id: i64,
    player_id: i64,
    cursor: i64,
) -> ApiResult<i64> {
    let stored: i64 = sqlx::query_scalar(
        "INSERT INTO award_reads (world_id, player_id, last_ledger_id)
         SELECT $1, $2, GREATEST(0, LEAST($3, COALESCE(
             (SELECT max(id) FROM ledger
              WHERE world_id = $1 AND player_id = $2 AND reason = 'pr_award'), 0)))
         ON CONFLICT (world_id, player_id) DO UPDATE
         SET last_ledger_id = GREATEST(award_reads.last_ledger_id, EXCLUDED.last_ledger_id),
             updated_at = now()
         RETURNING last_ledger_id",
    )
    .bind(world_id)
    .bind(player_id)
    .bind(cursor)
    .fetch_one(conn)
    .await?;
    Ok(stored)
}

/// 调用者在本世界尚未看过的发奖（旧到新，最多 [`SUMMARY_AWARDS`] 条）与摘要的发奖游标：
/// 列出的最后一笔的账本编号，没有时为当前已读位置。PR 编号取自发奖记录，不解析说明文字。
async fn unseen_awards(
    conn: &mut sqlx::PgConnection,
    world_id: i64,
    player_id: i64,
) -> ApiResult<(Vec<Value>, i64)> {
    let seen = award_cursor(conn, world_id, player_id).await?;
    let rows: Vec<(i64, i64, i32)> = sqlx::query_as(
        "SELECT l.id, a.pr_number, l.delta FROM ledger l
         JOIN pr_awards a ON a.admin_action_id = l.admin_action_id
         WHERE l.world_id = $1 AND l.player_id = $2 AND l.reason = 'pr_award' AND l.id > $3
         ORDER BY l.id LIMIT $4",
    )
    .bind(world_id)
    .bind(player_id)
    .bind(seen)
    .bind(SUMMARY_AWARDS)
    .fetch_all(conn)
    .await?;
    let cursor = rows.last().map_or(seen, |(id, _, _)| *id);
    let awards = rows
        .into_iter()
        .map(|(id, pr, amount)| json!({ "ledgerId": id, "pr": pr, "amount": amount }))
        .collect();
    Ok((awards, cursor))
}

async fn require_member(state: &AppState, player_id: i64) -> ApiResult<()> {
    let member: Option<i64> = sqlx::query_scalar(
        "SELECT player_id FROM memberships WHERE world_id = $1 AND player_id = $2",
    )
    .bind(state.world_id)
    .bind(player_id)
    .fetch_optional(&state.pool)
    .await?;
    member.map(|_| ()).ok_or_else(ApiError::not_member)
}

/// 离线摘要：自己不在时别人在自己岛上做了什么——已读之后、操作者不是岛主的事件按类型计数，
/// 外加最近几条（新到旧，正文按屏蔽规则）；另列出自己还没看过的贡献奖励（`awards`，旧到新）
/// 与关闭摘要时回传的 `awardCursor`。还没入驻时返回空摘要。只读。
async fn summary(
    State(state): State<AppState>,
    Session(player): Session,
) -> ApiResult<Json<Value>> {
    let mut conn = state.pool.acquire().await?;
    let (awards, award_cursor) = unseen_awards(&mut conn, state.world_id, player.id).await?;
    let row: Option<(i64, i64, i64)> = sqlx::query_as(
        "SELECT i.id, i.version, COALESCE(r.last_seq, 0) FROM islands i
         LEFT JOIN island_reads r ON r.island_id = i.id AND r.player_id = i.owner_id
         WHERE i.world_id = $1 AND i.owner_id = $2",
    )
    .bind(state.world_id)
    .bind(player.id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((island_id, current, last)) = row else {
        return Ok(Json(json!({
            "islandId": null,
            "lastReadSeq": 0,
            "currentSeq": 0,
            "counts": {},
            "recent": [],
            "awards": awards,
            "awardCursor": award_cursor,
        })));
    };
    // 摘要的岛就是调用者自己的岛，岛主即 player.id。
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT type, count(*) FROM events
         WHERE island_id = $1 AND seq > $2 AND actor_id <> $3 GROUP BY type",
    )
    .bind(island_id)
    .bind(last)
    .bind(player.id)
    .fetch_all(&mut *conn)
    .await?;
    let counts: serde_json::Map<String, Value> =
        counts.into_iter().map(|(t, n)| (t, json!(n))).collect();
    let rows: Vec<EventRow> = sqlx::query_as(
        "SELECT e.seq, to_char(e.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), p.nickname, e.payload
         FROM events e JOIN players p ON p.id = e.actor_id
         WHERE e.island_id = $1 AND e.seq > $2 AND e.actor_id <> $4
         ORDER BY e.seq DESC LIMIT $3",
    )
    .bind(island_id)
    .bind(last)
    .bind(SUMMARY_RECENT)
    .bind(player.id)
    .fetch_all(&mut *conn)
    .await?;
    let recent = render_events(&mut conn, state.world_id, rows).await?;
    Ok(Json(json!({
        "islandId": island_id,
        "lastReadSeq": last,
        "currentSeq": current,
        "counts": counts,
        "recent": recent,
        "awards": awards,
        "awardCursor": award_cursor,
    })))
}
