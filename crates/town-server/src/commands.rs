//! 写命令：入驻与建造/上架。每条命令带幂等键，在单个事务内完成业务写入、账本和岛史。

use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use town_core::island::{Action, Building, EventPayload, IslandState, Listing, simulate};
use town_core::terrain::Terrain;
use town_core::{Kind, RULES_VERSION, RuleError, STARTING_BALANCE};

use crate::AppState;
use crate::auth::{Player, digest};
use crate::error::{ApiError, ApiResult};

const MAX_KEY_LEN: usize = 128;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Command {
    Settle,
    #[serde(rename = "claim_daily")]
    ClaimDaily,
    Apply {
        #[serde(rename = "islandId")]
        island_id: i64,
        #[serde(rename = "expectedVersion")]
        expected_version: i64,
        actions: Vec<Action>,
    },
    Buy {
        #[serde(rename = "listingId")]
        listing_id: i64,
        /// 只用于提示：价格没变时版本不同（例如店主补了货）不阻止成交。
        #[serde(rename = "expectedListingVersion")]
        _expected_listing_version: i64,
        #[serde(rename = "expectedPrice")]
        expected_price: u32,
    },
}

/// 执行一条命令。相同主体、相同键、相同内容返回原结果；换内容返回 IDEMPOTENCY_CONFLICT。
/// 业务失败时整个事务回滚，命令记录也不保留，可用同一键重试。
pub async fn execute(
    state: &AppState,
    player: &Player,
    key: Option<&str>,
    body: Value,
) -> ApiResult<Value> {
    let key = key
        .filter(|k| !k.is_empty() && k.len() <= MAX_KEY_LEN)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "IDEMPOTENCY_KEY_REQUIRED",
                "写请求需要 1–128 字符的 Idempotency-Key",
            )
        })?;
    let hash = digest(&body.to_string());
    let mut tx = state.pool.begin().await?;

    let inserted: Option<i64> = sqlx::query_scalar(
        "INSERT INTO commands (player_id, idempotency_key, payload_hash) VALUES ($1, $2, $3)
         ON CONFLICT (player_id, idempotency_key) DO NOTHING RETURNING id",
    )
    .bind(player.id)
    .bind(key)
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(command_id) = inserted else {
        let (old_hash, result): (Vec<u8>, Option<Value>) = sqlx::query_as(
            "SELECT payload_hash, result FROM commands WHERE player_id = $1 AND idempotency_key = $2",
        )
        .bind(player.id)
        .bind(key)
        .fetch_one(&mut *tx)
        .await?;
        if old_hash != hash {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "IDEMPOTENCY_CONFLICT",
                "同一个 Idempotency-Key 不能用于不同内容",
            ));
        }
        return Ok(result.unwrap_or(Value::Null));
    };

    let command: Command = serde_json::from_value(body)
        .map_err(|e| ApiError::bad_request(format!("命令格式错误：{e}")))?;
    let result = match command {
        Command::Settle => settle(&mut tx, state, player, command_id).await?,
        Command::ClaimDaily => claim_daily_command(&mut tx, state, player, command_id).await?,
        Command::Apply {
            island_id,
            expected_version,
            actions,
        } => {
            apply(
                &mut tx,
                state,
                player,
                command_id,
                island_id,
                expected_version,
                &actions,
            )
            .await?
        }
        Command::Buy {
            listing_id,
            expected_price,
            ..
        } => {
            buy(
                &mut tx,
                state,
                player,
                command_id,
                listing_id,
                expected_price,
            )
            .await?
        }
    };

    sqlx::query("UPDATE commands SET result = $1 WHERE id = $2")
        .bind(&result)
        .bind(command_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result)
}

/// 入驻：首次加入世界时发 100 币并生成小岛；之后重复调用只返回现状。
async fn settle(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
) -> ApiResult<Value> {
    let joined: Option<i64> = sqlx::query_scalar(
        "INSERT INTO memberships (world_id, player_id, balance) VALUES ($1, $2, $3)
         ON CONFLICT (world_id, player_id) DO NOTHING RETURNING player_id",
    )
    .bind(state.world_id)
    .bind(player.id)
    .bind(STARTING_BALANCE as i32)
    .fetch_optional(&mut *tx)
    .await?;

    if joined.is_some() {
        // 地图种子 = 世界种子 + 玩家编号，相同环境下可复现
        let seed = state.map_seed.wrapping_add(player.id);
        let terrain = Terrain::generate(seed as u64);
        let island_id: i64 = sqlx::query_scalar(
            "INSERT INTO islands (world_id, owner_id, seed, terrain_v1) VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(state.world_id)
        .bind(player.id)
        .bind(seed)
        .bind(terrain.to_text())
        .fetch_one(&mut *tx)
        .await?;
        write_ledger(
            tx,
            state,
            player.id,
            command_id,
            STARTING_BALANCE as i32,
            "settle",
            STARTING_BALANCE,
        )
        .await?;
        let event = EventPayload::Settled {
            nickname: player.nickname.clone(),
            balance: STARTING_BALANCE,
        };
        write_events(tx, state, player, command_id, island_id, 0, &[event]).await?;
    }

    let (balance, island_id): (i32, i64) = sqlx::query_as(
        "SELECT m.balance, i.id FROM memberships m
         JOIN islands i ON i.world_id = m.world_id AND i.owner_id = m.player_id
         WHERE m.world_id = $1 AND m.player_id = $2",
    )
    .bind(state.world_id)
    .bind(player.id)
    .fetch_one(&mut *tx)
    .await?;
    Ok(json!({ "balance": balance, "islandId": island_id }))
}

/// 每日委托：锁成员行，按世界日（取数据库时钟）判定，发 5 币并记 daily 账本。
async fn claim_daily_command(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
) -> ApiResult<Value> {
    let row: Option<(i32, Option<i32>)> = sqlx::query_as(
        "SELECT balance, last_claim_day FROM memberships WHERE world_id = $1 AND player_id = $2 FOR UPDATE",
    )
    .bind(state.world_id)
    .bind(player.id)
    .fetch_optional(&mut *tx)
    .await?;
    let (balance, last_claim_day) = row.ok_or_else(ApiError::not_member)?;
    let (epoch, now): (i64, i64) = sqlx::query_as(
        "SELECT floor(extract(epoch from epoch))::BIGINT, floor(extract(epoch from now()))::BIGINT
         FROM worlds WHERE id = $1",
    )
    .bind(state.world_id)
    .fetch_one(&mut *tx)
    .await?;
    let today = town_core::world_day(epoch, now);
    let after = town_core::trade::claim_daily(balance as u32, last_claim_day.map(i64::from), today)
        .map_err(|e| ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: e.code(),
            message: e.to_string(),
            index: None,
        })?;
    sqlx::query(
        "UPDATE memberships SET balance = $1, last_claim_day = $2 WHERE world_id = $3 AND player_id = $4",
    )
    .bind(after as i32)
    .bind(today as i32)
    .bind(state.world_id)
    .bind(player.id)
    .execute(&mut *tx)
    .await?;
    write_ledger(
        tx,
        state,
        player.id,
        command_id,
        (after - balance as u32) as i32,
        "daily",
        after,
    )
    .await?;
    Ok(json!({ "balance": after }))
}

/// 岛屿行与规则状态。
pub struct LoadedIsland {
    pub id: i64,
    pub owner_id: i64,
    pub version: i64,
    pub state: IslandState,
    /// 商品行编号与版本（尚未上架为 None）。
    pub listing_row: Option<(i64, i64)>,
    /// 与 state.buildings 一一对应的数据库编号。
    pub building_ids: Vec<i64>,
}

/// 读取一座岛。lock 为真时对岛行加 FOR UPDATE。
pub async fn load_island(
    conn: &mut PgConnection,
    world_id: i64,
    island_id: i64,
    lock: bool,
) -> ApiResult<LoadedIsland> {
    let sql = if lock {
        "SELECT id, owner_id, version, terrain_v1 FROM islands WHERE id = $1 AND world_id = $2 FOR UPDATE"
    } else {
        "SELECT id, owner_id, version, terrain_v1 FROM islands WHERE id = $1 AND world_id = $2"
    };
    let row: Option<(i64, i64, i64, String)> = sqlx::query_as(sql)
        .bind(island_id)
        .bind(world_id)
        .fetch_optional(&mut *conn)
        .await?;
    let (id, owner_id, version, terrain_text) = row.ok_or_else(ApiError::island_not_found)?;
    let terrain = Terrain::from_text(&terrain_text).ok_or_else(|| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "地形数据损坏",
        )
    })?;

    let rows: Vec<(i64, String, i16, i16, Option<String>)> = sqlx::query_as(
        "SELECT id, kind, x, y, name FROM buildings WHERE island_id = $1 ORDER BY id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut building_ids = Vec::with_capacity(rows.len());
    let mut buildings = Vec::with_capacity(rows.len());
    for (bid, kind, x, y, name) in rows {
        building_ids.push(bid);
        buildings.push(Building {
            kind: parse_kind(&kind)?,
            x: x as u8,
            y: y as u8,
            name,
        });
    }

    let listing: Option<(String, String, String, i32, i32, i64, i64)> = sqlx::query_as(
        "SELECT l.name, l.description, l.icon, l.price, l.stock, l.id, l.version FROM listings l
         JOIN buildings b ON b.id = l.shop_id WHERE b.island_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let listing_row = listing.as_ref().map(|l| (l.5, l.6));
    let listing = match listing {
        Some((name, description, icon, price, stock, _, _)) => Some(Listing {
            name,
            description,
            icon: serde_json::from_value(Value::String(icon)).map_err(|_| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL",
                    "图标数据损坏",
                )
            })?,
            price: price as u32,
            stock: stock as u32,
        }),
        None => None,
    };

    Ok(LoadedIsland {
        id,
        owner_id,
        version,
        state: IslandState {
            terrain,
            buildings,
            listing,
        },
        listing_row,
        building_ids,
    })
}

fn parse_kind(kind: &str) -> ApiResult<Kind> {
    serde_json::from_value(Value::String(kind.to_owned())).map_err(|_| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "建筑数据损坏",
        )
    })
}

fn kind_str(kind: Kind) -> &'static str {
    match kind {
        Kind::Home => "home",
        Kind::Tree => "tree",
        Kind::Shop => "shop",
    }
}

/// 当前成员余额；lock 为真时锁成员行。
pub async fn member_balance(
    conn: &mut PgConnection,
    world_id: i64,
    player_id: i64,
    lock: bool,
) -> ApiResult<u32> {
    let sql = if lock {
        "SELECT balance FROM memberships WHERE world_id = $1 AND player_id = $2 FOR UPDATE"
    } else {
        "SELECT balance FROM memberships WHERE world_id = $1 AND player_id = $2"
    };
    let balance: Option<i32> = sqlx::query_scalar(sql)
        .bind(world_id)
        .bind(player_id)
        .fetch_optional(&mut *conn)
        .await?;
    balance.map(|b| b as u32).ok_or_else(ApiError::not_member)
}

/// 建造与上架。锁顺序固定为：岛（按编号）→ 成员（按玩家编号）→ 商品。
#[allow(clippy::too_many_arguments)]
async fn apply(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island_id: i64,
    expected_version: i64,
    actions: &[Action],
) -> ApiResult<Value> {
    let island = load_island(tx, state.world_id, island_id, true).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    if island.version != expected_version {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "STATE_CHANGED",
            "岛上状态已变化，请重新预览",
        ));
    }
    let balance = member_balance(tx, state.world_id, player.id, true).await?;
    // 商品行最后锁（岛 → 成员 → 商品）。这是锁住商品后的防御性重读（买家必须先持有卖家岛锁，已提交的购买会推进岛版本并触发 STATE_CHANGED）。
    let island = if island.listing_row.is_some() {
        sqlx::query(
            "SELECT l.id FROM listings l JOIN buildings b ON b.id = l.shop_id WHERE b.island_id = $1 FOR UPDATE OF l",
        )
        .bind(island.id)
        .execute(&mut *tx)
        .await?;
        load_island(tx, state.world_id, island_id, true).await?
    } else {
        island
    };
    let outcome = simulate(&island.state, balance, actions)?;

    let mut shop_id = island
        .state
        .buildings
        .iter()
        .position(|b| b.kind == Kind::Shop)
        .map(|i| island.building_ids[i]);
    for b in &outcome.state.buildings[island.state.buildings.len()..] {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO buildings (island_id, x, y, kind, name, creator_id) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(island.id)
        .bind(b.x as i16)
        .bind(b.y as i16)
        .bind(kind_str(b.kind))
        .bind(&b.name)
        .bind(player.id)
        .fetch_one(&mut *tx)
        .await?;
        if b.kind == Kind::Shop {
            shop_id = Some(id);
        }
    }
    if let (None, Some(l)) = (&island.state.listing, &outcome.state.listing) {
        let icon = serde_json::to_value(l.icon).unwrap_or_default();
        sqlx::query(
            "INSERT INTO listings (shop_id, name, description, icon, price, stock) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(shop_id)
        .bind(&l.name)
        .bind(&l.description)
        .bind(icon.as_str())
        .bind(l.price as i32)
        .bind(l.stock as i32)
        .execute(&mut *tx)
        .await?;
    } else if let (Some(old), Some(new), Some((listing_id, _))) = (
        &island.state.listing,
        &outcome.state.listing,
        island.listing_row,
    ) && (old.stock != new.stock || old.price != new.price)
    {
        sqlx::query(
            "UPDATE listings SET stock = $1, price = $2, version = version + 1 WHERE id = $3",
        )
        .bind(new.stock as i32)
        .bind(new.price as i32)
        .bind(listing_id)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query("UPDATE memberships SET balance = $1 WHERE world_id = $2 AND player_id = $3")
        .bind(outcome.balance_after as i32)
        .bind(state.world_id)
        .bind(player.id)
        .execute(&mut *tx)
        .await?;
    if outcome.spent > 0 {
        write_ledger(
            tx,
            state,
            player.id,
            command_id,
            -(outcome.spent as i32),
            "build",
            outcome.balance_after,
        )
        .await?;
    }
    let version = write_events(
        tx,
        state,
        player,
        command_id,
        island.id,
        island.version,
        &outcome.events,
    )
    .await?;

    Ok(json!({
        "balance": outcome.balance_after,
        "islandId": island.id,
        "version": version,
        "spent": outcome.spent,
    }))
}

/// 跨岛购买一件商品。
///
/// 先不加锁地从商品找到卖家岛与店主，再按全局顺序加锁：
/// 岛（买家岛与卖家岛，按编号升序）→ 成员（买卖双方，按玩家编号升序）→ 商品行。
/// 锁住之后重读商品与余额再做判断，不依据加锁前读到的数据成交。
async fn buy(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    listing_id: i64,
    expected_price: u32,
) -> ApiResult<Value> {
    // 同世界：其他世界或不存在的商品一律 404
    let seller: Option<(i64, i64)> = sqlx::query_as(
        "SELECT i.id, i.owner_id FROM listings l
         JOIN buildings b ON b.id = l.shop_id
         JOIN islands i ON i.id = b.island_id
         WHERE l.id = $1 AND i.world_id = $2",
    )
    .bind(listing_id)
    .bind(state.world_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (seller_island_id, seller_id) = seller.ok_or_else(listing_not_found)?;
    // 买家必须已入驻（入驻时同时建岛），购入事件写在买家岛上
    let buyer_island_id: i64 =
        sqlx::query_scalar("SELECT id FROM islands WHERE world_id = $1 AND owner_id = $2")
            .bind(state.world_id)
            .bind(player.id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(ApiError::not_member)?;

    // 1) 岛：按编号升序（自买时两者相同，只锁一次）
    let mut island_ids = vec![buyer_island_id, seller_island_id];
    island_ids.sort_unstable();
    island_ids.dedup();
    let mut versions = Vec::with_capacity(island_ids.len());
    for id in &island_ids {
        let version: i64 =
            sqlx::query_scalar("SELECT version FROM islands WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        versions.push(version);
    }
    let version_of = |id: i64| versions[island_ids.binary_search(&id).expect("上面已锁")];
    // 2) 成员：按玩家编号升序
    let mut player_ids = vec![player.id, seller_id];
    player_ids.sort_unstable();
    player_ids.dedup();
    let mut balances = Vec::with_capacity(player_ids.len());
    for id in &player_ids {
        balances.push(member_balance(tx, state.world_id, *id, true).await?);
    }
    let balance_of = |id: i64| balances[player_ids.binary_search(&id).expect("上面已锁")];
    // 3) 商品行，锁住后重读（店名一并取出作快照）
    let row: Option<(String, String, String, i32, i32, Option<String>)> = sqlx::query_as(
        "SELECT l.name, l.description, l.icon, l.price, l.stock, b.name FROM listings l
         JOIN buildings b ON b.id = l.shop_id
         WHERE l.id = $1 AND b.island_id = $2 FOR UPDATE OF l",
    )
    .bind(listing_id)
    .bind(seller_island_id)
    .fetch_optional(&mut *tx)
    .await?;
    let listing = match &row {
        Some((name, description, icon, price, stock, _)) => Some(Listing {
            name: name.clone(),
            description: description.clone(),
            icon: serde_json::from_value(Value::String(icon.clone())).map_err(|_| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL",
                    "图标数据损坏",
                )
            })?,
            price: *price as u32,
            stock: *stock as u32,
        }),
        None => None,
    };

    let price = town_core::trade::check_purchase(
        listing.as_ref(),
        balance_of(player.id),
        expected_price,
        seller_id == player.id,
    )
    .map_err(|e| ApiError {
        status: if e == RuleError::ListingNotFound {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        },
        code: e.code(),
        message: e.to_string(),
        index: None,
    })?;
    let (Some(listing), Some((_, _, icon, _, _, shop_name))) = (listing, row) else {
        return Err(listing_not_found());
    };
    let shop_name = shop_name.unwrap_or_default();

    let stock: i32 = sqlx::query_scalar(
        "UPDATE listings SET stock = stock - 1, version = version + 1 WHERE id = $1 RETURNING stock",
    )
    .bind(listing_id)
    .fetch_one(&mut *tx)
    .await?;
    let buyer_after = balance_of(player.id) - price;
    let seller_after = balance_of(seller_id) + price;
    for (id, balance) in [(player.id, buyer_after), (seller_id, seller_after)] {
        sqlx::query("UPDATE memberships SET balance = $1 WHERE world_id = $2 AND player_id = $3")
            .bind(balance as i32)
            .bind(state.world_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let purchase_id: i64 = sqlx::query_scalar(
        "INSERT INTO purchases (world_id, command_id, buyer_id, seller_id, listing_id, seller_island_id,
                                unit_price, shop_name, product_name, icon)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(state.world_id)
    .bind(command_id)
    .bind(player.id)
    .bind(seller_id)
    .bind(listing_id)
    .bind(seller_island_id)
    .bind(price as i32)
    .bind(&shop_name)
    .bind(&listing.name)
    .bind(&icon)
    .fetch_one(&mut *tx)
    .await?;
    write_ledger(
        tx,
        state,
        player.id,
        command_id,
        -(price as i32),
        "purchase",
        buyer_after,
    )
    .await?;
    write_ledger(
        tx,
        state,
        seller_id,
        command_id,
        price as i32,
        "sale",
        seller_after,
    )
    .await?;

    let seller_nickname: String = sqlx::query_scalar("SELECT nickname FROM players WHERE id = $1")
        .bind(seller_id)
        .fetch_one(&mut *tx)
        .await?;
    let sold = EventPayload::Sold {
        purchase_id,
        buyer: player.nickname.clone(),
        name: listing.name.clone(),
        price,
    };
    let bought = EventPayload::Bought {
        purchase_id,
        seller: seller_nickname,
        shop: shop_name,
        name: listing.name,
        price,
    };
    write_events(
        tx,
        state,
        player,
        command_id,
        seller_island_id,
        version_of(seller_island_id),
        &[sold],
    )
    .await?;
    write_events(
        tx,
        state,
        player,
        command_id,
        buyer_island_id,
        version_of(buyer_island_id),
        &[bought],
    )
    .await?;

    Ok(json!({ "balance": buyer_after, "purchaseId": purchase_id, "stock": stock }))
}

fn listing_not_found() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "LISTING_NOT_FOUND",
        RuleError::ListingNotFound.to_string(),
    )
}

async fn write_ledger(
    tx: &mut PgConnection,
    state: &AppState,
    player_id: i64,
    command_id: i64,
    delta: i32,
    reason: &str,
    balance_after: u32,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO ledger (command_id, world_id, player_id, delta, reason, balance_after) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(command_id)
    .bind(state.world_id)
    .bind(player_id)
    .bind(delta)
    .bind(reason)
    .bind(balance_after as i32)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// 追加岛史事件，返回岛的新版本号（= 最后一个事件序号）。
async fn write_events(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island_id: i64,
    version: i64,
    events: &[EventPayload],
) -> ApiResult<i64> {
    let mut seq = version;
    for event in events {
        seq += 1;
        sqlx::query(
            "INSERT INTO events (island_id, seq, world_id, command_id, type, actor_id, schema_version, payload)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(island_id)
        .bind(seq)
        .bind(state.world_id)
        .bind(command_id)
        .bind(event.kind())
        .bind(player.id)
        .bind(RULES_VERSION as i32)
        .bind(serde_json::to_value(event).unwrap_or_default())
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE islands SET version = $1 WHERE id = $2")
        .bind(seq)
        .bind(island_id)
        .execute(&mut *tx)
        .await?;
    Ok(seq)
}

/// 只读预览：与提交共用规则，不写库。
pub async fn preview(
    pool: &PgPool,
    world_id: i64,
    player: &Player,
    island_id: i64,
    actions: &[Action],
) -> ApiResult<Value> {
    let mut conn = pool.acquire().await?;
    let island = load_island(&mut conn, world_id, island_id, false).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    let balance = member_balance(&mut conn, world_id, player.id, false).await?;
    let outcome = simulate(&island.state, balance, actions)?;
    let costs: Vec<u32> = actions
        .iter()
        .map(|a| match a {
            Action::Build { kind, .. } => kind.cost(),
            Action::List { stock, .. } | Action::Restock { stock } => {
                stock * town_core::RESTOCK_UNIT_COST
            }
            Action::SetPrice { .. } => 0,
        })
        .collect();
    Ok(json!({
        "expectedVersion": island.version,
        "costs": costs,
        "spent": outcome.spent,
        "balanceAfter": outcome.balance_after,
        "events": outcome.events,
    }))
}
