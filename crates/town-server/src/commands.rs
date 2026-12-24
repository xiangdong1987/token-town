//! 写命令：入驻与建造/上架。每条命令带幂等键，在单个事务内完成业务写入、账本和岛史。

use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use town_core::island::{Action, Building, EventPayload, Icon, IslandState, Listing, simulate};
use town_core::terrain::Terrain;
use town_core::wonder::{Cell, Wonder};
use town_core::{Kind, RULES_VERSION, RuleError, STARTING_BALANCE};

use crate::auth::{Player, digest};
use crate::error::{ApiError, ApiResult};
use crate::{AppState, IslandChanged, Notice};

mod design;
mod economy;
mod wonder;

pub use design::preview_redesign;
pub use wonder::preview as preview_wonder;

const MAX_KEY_LEN: usize = 128;
/// 提案确认专用的幂等键前缀（`proposal:<编号>`），玩家自己的请求不能用。
pub const PROPOSAL_KEY_PREFIX: &str = "proposal:";

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Command {
    Settle,
    Redesign {
        #[serde(rename = "islandId")]
        island_id: i64,
        #[serde(rename = "expectedVersion")]
        expected_version: i64,
        edit: town_core::design::Edit,
    },
    Economy {
        #[serde(rename = "islandId")]
        island_id: i64,
        sale: Option<economy::Sale>,
    },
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
        /// 报价必须包含最近一次店铺或商品改名，单纯补货不阻止成交。
        #[serde(rename = "expectedListingVersion")]
        expected_listing_version: i64,
        #[serde(rename = "expectedPrice")]
        expected_price: u32,
    },
    /// 岛主给本岛一条事件写手记。
    #[serde(rename = "write_note")]
    WriteNote {
        #[serde(rename = "islandId")]
        island_id: i64,
        #[serde(rename = "aboutSeq")]
        about_seq: i64,
        text: String,
    },
    /// 成员在一座有店的岛的签名簿上留言。
    #[serde(rename = "leave_message")]
    LeaveMessage {
        #[serde(rename = "islandId")]
        island_id: i64,
        text: String,
    },
    /// 签名簿所在岛的岛主隐藏一条留言。
    #[serde(rename = "hide_message")]
    HideMessage {
        #[serde(rename = "contentId")]
        content_id: i64,
    },
    /// 成员举报一条内容；每人每条只记一次。
    Report {
        #[serde(rename = "contentId")]
        content_id: i64,
    },
    /// 建一件奇观，只由提案确认发出（见 [`wonder::place`]）。
    #[serde(rename = "place_wonder")]
    PlaceWonder {
        #[serde(rename = "islandId")]
        island_id: i64,
        title: String,
        description: String,
        model: String,
        pieces: u32,
        #[serde(rename = "pieceHeight")]
        piece_height: u32,
        content: String,
        cells: Vec<Cell>,
        replaces: Option<i64>,
    },
    /// 岛主拆除本岛的一件奇观。
    #[serde(rename = "remove_wonder")]
    RemoveWonder {
        #[serde(rename = "islandId")]
        island_id: i64,
        #[serde(rename = "wonderId")]
        wonder_id: i64,
    },
    /// 成员举报别人的一件奇观；每人每件只记一次。
    #[serde(rename = "report_wonder")]
    ReportWonder {
        #[serde(rename = "wonderId")]
        wonder_id: i64,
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
    if key.starts_with(PROPOSAL_KEY_PREFIX) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "IDEMPOTENCY_KEY_RESERVED",
            "proposal: 开头的 Idempotency-Key 留给提案确认",
        ));
    }
    let mut tx = state.pool.begin().await?;
    let (result, changed) = run(&mut tx, state, player, key, body).await?;
    tx.commit().await?;
    notify_islands(state, &changed);
    Ok(result)
}

/// 提交之后才通知；没有订阅者时 send 报错，忽略即可。
pub fn notify_islands(state: &AppState, changed: &Changed) {
    for &(island_id, version) in changed {
        let _ = state.events.send(Notice::Island(IslandChanged {
            world_id: state.world_id,
            island_id,
            version,
        }));
    }
}

/// 在调用方的事务里执行一条命令（/commands 与提案确认共用的唯一执行路径）：
/// 先写命令记录（同键同内容返回原结果），再分派业务，最后存结果。不提交、不通知，
/// 调用方提交后再用 [`notify_islands`] 通知返回的岛。出错时调用方必须回滚这个事务（或保存点）。
pub async fn run(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    key: &str,
    body: Value,
) -> ApiResult<(Value, Changed)> {
    let hash = digest(&body.to_string());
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
        return Ok((result.unwrap_or(Value::Null), Vec::new()));
    };

    let command: Command = serde_json::from_value(body)
        .map_err(|e| ApiError::bad_request(format!("命令格式错误：{e}")))?;
    let (result, changed) = match command {
        Command::Redesign {
            island_id,
            expected_version,
            edit,
        } => {
            design::execute(
                tx,
                state,
                player,
                command_id,
                island_id,
                expected_version,
                edit,
            )
            .await?
        }
        Command::Economy { island_id, sale } => {
            let mut island = load_island(tx, state.world_id, island_id, true).await?;
            if island.owner_id != player.id {
                return Err(ApiError::not_owner());
            }
            let version = island.version;
            let response = economy::sync(tx, state, player, command_id, &mut island, sale).await?;
            let changed = if island.version != version {
                vec![(island.id, island.version)]
            } else {
                vec![]
            };
            (response, changed)
        }
        Command::Settle => settle(tx, state, player, command_id).await?,
        Command::ClaimDaily => (
            claim_daily_command(tx, state, player, command_id).await?,
            Vec::new(),
        ),
        Command::Apply {
            island_id,
            expected_version,
            actions,
        } => {
            apply(
                tx,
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
            expected_listing_version,
        } => {
            buy(
                tx,
                state,
                player,
                command_id,
                listing_id,
                expected_price,
                expected_listing_version,
            )
            .await?
        }
        Command::WriteNote {
            island_id,
            about_seq,
            text,
        } => write_note(tx, state, player, command_id, island_id, about_seq, &text).await?,
        Command::LeaveMessage { island_id, text } => {
            leave_message(tx, state, player, command_id, island_id, &text).await?
        }
        // 隐藏与举报不改岛版本，不发通知。
        Command::HideMessage { content_id } => (
            hide_message(tx, state, player, content_id).await?,
            Vec::new(),
        ),
        Command::Report { content_id } => {
            (report(tx, state, player, content_id).await?, Vec::new())
        }
        Command::PlaceWonder {
            island_id,
            title,
            description,
            model,
            pieces,
            piece_height,
            content,
            cells,
            replaces,
        } => {
            // 只有提案确认能用这个前缀（见 execute）。
            if !key.starts_with(PROPOSAL_KEY_PREFIX) {
                return Err(ApiError::bad_request("奇观只能通过 AI 提案提交"));
            }
            // 不信任库里存的提案内容，确认时重新清洗。
            let draft = crate::wonders::sanitize(
                island_id,
                &title,
                &description,
                &model,
                pieces,
                piece_height,
                &content,
                &cells,
                replaces,
            )?;
            wonder::place(tx, state, player, command_id, draft).await?
        }
        Command::RemoveWonder {
            island_id,
            wonder_id,
        } => wonder::remove(tx, state, player, command_id, island_id, wonder_id).await?,
        Command::ReportWonder { wonder_id } => wonder::report(tx, state, player, wonder_id).await?,
    };

    sqlx::query("UPDATE commands SET result = $1 WHERE id = $2")
        .bind(&result)
        .bind(command_id)
        .execute(&mut *tx)
        .await?;
    Ok((result, changed))
}

/// 本命令改变了版本的岛：（岛编号, 新版本）。
pub type Changed = Vec<(i64, i64)>;

/// 入驻：首次加入世界时发 100 币并生成小岛；之后重复调用只返回现状。
async fn settle(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
) -> ApiResult<(Value, Changed)> {
    let mut changed = Vec::new();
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
        let version = write_events(tx, state, player, command_id, island_id, 0, &[event]).await?;
        changed.push((island_id, version));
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
    Ok((
        json!({ "balance": balance, "islandId": island_id }),
        changed,
    ))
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
    ensure_not_frozen(tx, state.world_id, player.id, false).await?;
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
            extra: None,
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
    pub original_terrain: Terrain,
    pub id: i64,
    pub owner_id: i64,
    pub version: i64,
    pub state: IslandState,
    /// 商品行编号与版本（尚未上架为 None）。
    pub listing_row: Option<(i64, i64)>,
    /// 与 state.buildings 一一对应的数据库编号。
    pub building_ids: Vec<i64>,
    /// 库里存的商品图标原文（本版不认识的贡献图标在 state 里只是替身，对外显示用这个）。
    pub listing_icon: Option<String>,
}

/// 读取一座岛。lock 为真时对岛行加 FOR UPDATE。
pub async fn load_island(
    conn: &mut PgConnection,
    world_id: i64,
    island_id: i64,
    lock: bool,
) -> ApiResult<LoadedIsland> {
    let sql = if lock {
        "SELECT id, owner_id, version, terrain_v1, design FROM islands WHERE id = $1 AND world_id = $2 FOR UPDATE"
    } else {
        "SELECT id, owner_id, version, terrain_v1, design FROM islands WHERE id = $1 AND world_id = $2"
    };
    let row: Option<(
        i64,
        i64,
        i64,
        String,
        sqlx::types::Json<town_core::design::Design>,
    )> = sqlx::query_as(sql)
        .bind(island_id)
        .bind(world_id)
        .fetch_optional(&mut *conn)
        .await?;
    let (id, owner_id, version, terrain_text, sqlx::types::Json(design)) =
        row.ok_or_else(ApiError::island_not_found)?;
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
    let listing_icon = listing.as_ref().map(|l| l.2.clone());
    let listing = match listing {
        Some((name, description, icon, price, stock, _, _)) => Some(Listing {
            name,
            description,
            icon: parse_icon(&icon)?,
            price: price as u32,
            stock: stock as u32,
        }),
        None => None,
    };

    let wonders: Vec<(i64, sqlx::types::Json<Vec<Cell>>)> = sqlx::query_as(
        "SELECT id, cells FROM wonders WHERE island_id = $1 AND removed_at IS NULL ORDER BY id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let wonders = wonders
        .into_iter()
        .map(|(id, sqlx::types::Json(cells))| Wonder { id, cells })
        .collect();

    let original_terrain = terrain.clone();
    let mut terrain = terrain;
    for &(x, y) in &design.river_changes {
        terrain.toggle_river(x, y);
    }
    Ok(LoadedIsland {
        original_terrain,
        id,
        owner_id,
        version,
        state: IslandState {
            design,
            terrain,
            buildings,
            wonders,
            listing,
        },
        listing_row,
        building_ids,
        listing_icon,
    })
}

/// 读库里的建筑种类。本版不认识的贡献种类（新版本写下的 `c-<id>`）宽容地读成
/// [`Kind::UnknownDecor`]，对外显示为 `c-unknown`；该行的 `kind` 列从不被改写（搬迁只改坐标）。
fn parse_kind(kind: &str) -> ApiResult<Kind> {
    Kind::from_stored(kind).ok_or_else(|| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "建筑数据损坏",
        )
    })
}

/// 新建建筑写入 `kind` 列的文本。未知装饰只是读库时的占位，不能新建，更不能以 `c-unknown` 入库
/// （数据库约束同样拒绝 `c-unknown`）。
fn stored_kind(kind: Kind) -> &'static str {
    debug_assert!(kind != Kind::UnknownDecor, "未知装饰不得写入建筑表");
    kind.as_str()
}

/// 读库里的商品图标；本版不认识的贡献图标读成替身 [`town_core::contrib::UNKNOWN_ICON_STAND_IN`]。
/// 商品图标只在首次上架时写库，从不改写；对外显示与成交快照一律用库里存的原文。
fn parse_icon(icon: &str) -> ApiResult<Icon> {
    Icon::from_stored(icon)
        .map(|(icon, _)| icon)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL",
                "图标数据损坏",
            )
        })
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
/// 提案确认在这之前先锁提案行（提案 → 岛 → 成员 → 商品），见 proposals.rs。
#[allow(clippy::too_many_arguments)]
async fn apply(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island_id: i64,
    expected_version: i64,
    actions: &[Action],
) -> ApiResult<(Value, Changed)> {
    let mut island = load_island(tx, state.world_id, island_id, true).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    if island.version != expected_version {
        return Err(state_changed());
    }
    // 先按旧建筑与旧售价结算，避免补货、调价或新建筑追溯获利。
    economy::sync(tx, state, player, command_id, &mut island, None).await?;
    let balance = member_balance(tx, state.world_id, player.id, true).await?;
    ensure_not_frozen(tx, state.world_id, player.id, false).await?;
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
        .bind(stored_kind(b.kind))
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

    Ok((
        json!({
            "balance": outcome.balance_after,
            "islandId": island.id,
            "version": version,
            "spent": outcome.spent,
        }),
        vec![(island.id, version)],
    ))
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
    expected_listing_version: i64,
) -> ApiResult<(Value, Changed)> {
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
    // 买卖双方任一被冻结都不能成交（成员行已锁，与冻结处置串行）。
    for id in &player_ids {
        ensure_not_frozen(tx, state.world_id, *id, *id != player.id).await?;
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
            icon: parse_icon(icon)?,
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
    .map_err(purchase_error)?;
    let (Some(listing), Some((_, _, icon, _, _, shop_name))) = (listing, row) else {
        return Err(listing_not_found());
    };
    let name_version: i64 = sqlx::query_scalar("SELECT name_version FROM listings WHERE id=$1")
        .bind(listing_id)
        .fetch_one(&mut *tx)
        .await?;
    if expected_listing_version < name_version {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "NAME_CHANGED",
            "店名或商品名已变更，请重新确认",
        ));
    }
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
    let seller_version = write_events(
        tx,
        state,
        player,
        command_id,
        seller_island_id,
        version_of(seller_island_id),
        &[sold],
    )
    .await?;
    let buyer_version = write_events(
        tx,
        state,
        player,
        command_id,
        buyer_island_id,
        version_of(buyer_island_id),
        &[bought],
    )
    .await?;

    Ok((
        json!({ "balance": buyer_after, "purchaseId": purchase_id, "stock": stock }),
        vec![
            (seller_island_id, seller_version),
            (buyer_island_id, buyer_version),
        ],
    ))
}

/// 规则层错误（文本校验、无店等）一律 422。
fn rule_error(e: RuleError) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, e.code(), e.to_string())
}

fn content_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "CONTENT_NOT_FOUND", "找不到这条内容")
}

/// 锁岛行（只锁岛，不动钱，因而不锁成员与商品），返回（岛主, 版本）。
async fn lock_island(
    tx: &mut PgConnection,
    world_id: i64,
    island_id: i64,
) -> ApiResult<(i64, i64)> {
    sqlx::query_as(
        "SELECT owner_id, version FROM islands WHERE id = $1 AND world_id = $2 FOR UPDATE",
    )
    .bind(island_id)
    .bind(world_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::island_not_found)
}

async fn insert_content(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    island_id: i64,
    kind: &str,
    body: &str,
    about_seq: Option<i64>,
) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO content (world_id, island_id, author_id, kind, body, about_seq)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(state.world_id)
    .bind(island_id)
    .bind(player.id)
    .bind(kind)
    .bind(body)
    .bind(about_seq)
    .fetch_one(&mut *tx)
    .await?)
}

/// 手记规则（写入与提案预演共用）：只有岛主能写，所评事件须在本岛，正文按 clean_note 清洗。返回清洗后的正文。
async fn check_note(
    conn: &mut PgConnection,
    owner_id: i64,
    player: &Player,
    island_id: i64,
    about_seq: i64,
    text: &str,
) -> ApiResult<String> {
    if owner_id != player.id {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "NOT_OWNER",
            "只有岛主可以写手记",
        ));
    }
    let body = town_core::content::clean_note(text).map_err(rule_error)?;
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM events WHERE island_id = $1 AND seq = $2")
            .bind(island_id)
            .bind(about_seq)
            .fetch_optional(&mut *conn)
            .await?;
    if exists.is_none() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EVENT_NOT_FOUND",
            "本岛没有这条事件",
        ));
    }
    Ok(body)
}

/// 预演一条手记（不加锁、不写库），规则与 `write_note` 相同。
pub async fn preview_note(
    conn: &mut PgConnection,
    world_id: i64,
    player: &Player,
    island_id: i64,
    about_seq: i64,
    text: &str,
) -> ApiResult<Value> {
    let owner_id: Option<i64> =
        sqlx::query_scalar("SELECT owner_id FROM islands WHERE id = $1 AND world_id = $2")
            .bind(island_id)
            .bind(world_id)
            .fetch_optional(&mut *conn)
            .await?;
    let owner_id = owner_id.ok_or_else(ApiError::island_not_found)?;
    let body = check_note(conn, owner_id, player, island_id, about_seq, text).await?;
    Ok(json!({ "spent": 0, "aboutSeq": about_seq, "text": body }))
}

/// 手记：只限岛主，挂在本岛已有的事件上，并在本岛记 note_written。
async fn write_note(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island_id: i64,
    about_seq: i64,
    text: &str,
) -> ApiResult<(Value, Changed)> {
    let (owner_id, version) = lock_island(tx, state.world_id, island_id).await?;
    let body = check_note(tx, owner_id, player, island_id, about_seq, text).await?;
    let content_id =
        insert_content(tx, state, player, island_id, "note", &body, Some(about_seq)).await?;
    let event = EventPayload::NoteWritten {
        content_id,
        about_seq,
    };
    let version = write_events(tx, state, player, command_id, island_id, version, &[event]).await?;
    Ok((
        json!({ "contentId": content_id, "islandId": island_id, "version": version }),
        vec![(island_id, version)],
    ))
}

/// 留言：成员对任意有店的岛留言（包括自己的岛），并在该岛记 message_left。
async fn leave_message(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island_id: i64,
    text: &str,
) -> ApiResult<(Value, Changed)> {
    let (_, version) = lock_island(tx, state.world_id, island_id).await?;
    member_balance(tx, state.world_id, player.id, false).await?;
    let body = town_core::content::clean_message(text).map_err(rule_error)?;
    let has_shop: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM buildings WHERE island_id = $1 AND kind = 'shop'")
            .bind(island_id)
            .fetch_optional(&mut *tx)
            .await?;
    if has_shop.is_none() {
        return Err(rule_error(RuleError::ShopNotFound));
    }
    let content_id = insert_content(tx, state, player, island_id, "message", &body, None).await?;
    let event = EventPayload::MessageLeft { content_id };
    let version = write_events(tx, state, player, command_id, island_id, version, &[event]).await?;
    Ok((
        json!({ "contentId": content_id, "islandId": island_id, "version": version }),
        vec![(island_id, version)],
    ))
}

/// 岛主隐藏自己签名簿上的一条留言。已被运营屏蔽的保持 removed。
async fn hide_message(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    content_id: i64,
) -> ApiResult<Value> {
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT c.kind, i.owner_id FROM content c JOIN islands i ON i.id = c.island_id
         WHERE c.id = $1 AND c.world_id = $2 FOR UPDATE OF c",
    )
    .bind(content_id)
    .bind(state.world_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (kind, owner_id) = row.ok_or_else(content_not_found)?;
    if kind != "message" || owner_id != player.id {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "NOT_OWNER",
            "只有签名簿所在岛的岛主可以隐藏留言",
        ));
    }
    sqlx::query(
        "UPDATE content SET status = 'hidden_by_owner' WHERE id = $1 AND status = 'visible'",
    )
    .bind(content_id)
    .execute(&mut *tx)
    .await?;
    Ok(json!({ "contentId": content_id, "hidden": true }))
}

/// 举报：成员对本世界一条内容，重复举报不新增记录，返回相同结果。
async fn report(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    content_id: i64,
) -> ApiResult<Value> {
    member_balance(tx, state.world_id, player.id, false).await?;
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM content WHERE id = $1 AND world_id = $2")
            .bind(content_id)
            .bind(state.world_id)
            .fetch_optional(&mut *tx)
            .await?;
    exists.ok_or_else(content_not_found)?;
    sqlx::query(
        "INSERT INTO reports (content_id, reporter_id) VALUES ($1, $2)
         ON CONFLICT (content_id, reporter_id) DO NOTHING",
    )
    .bind(content_id)
    .bind(player.id)
    .execute(&mut *tx)
    .await?;
    Ok(json!({ "contentId": content_id, "reported": true }))
}

fn listing_not_found() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "LISTING_NOT_FOUND",
        RuleError::ListingNotFound.to_string(),
    )
}

/// 运营冻结了该成员时拒绝经济写入（建造与上架、购买、每日领取）。须在锁住成员行之后调用，
/// 这样与冻结处置（同样先锁成员行）串行。counterparty 为真表示被冻结的是交易对方。
async fn ensure_not_frozen(
    tx: &mut PgConnection,
    world_id: i64,
    player_id: i64,
    counterparty: bool,
) -> ApiResult<()> {
    let frozen: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM member_flags WHERE world_id = $1 AND player_id = $2 AND frozen)",
    )
    .bind(world_id)
    .bind(player_id)
    .fetch_one(&mut *tx)
    .await?;
    if !frozen {
        return Ok(());
    }
    Err(ApiError::new(
        StatusCode::FORBIDDEN,
        "ACCOUNT_FROZEN",
        if counterparty {
            "对方账号已被运营冻结，暂时不能交易"
        } else {
            "账号已被运营冻结，暂时不能交易；浏览和留言不受影响"
        },
    ))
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
    let (_, preview) = preview_apply(&mut conn, world_id, player, island_id, None, actions).await?;
    Ok(preview)
}

fn state_changed() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "STATE_CHANGED",
        "岛上状态已变化，请重新预览",
    )
}

/// 预演一批建造 / 经营动作（不加锁、不写库），返回（花费, 预览）。
/// 给了 expected_version 时，岛版本不同 → STATE_CHANGED。
pub async fn preview_apply(
    conn: &mut PgConnection,
    world_id: i64,
    player: &Player,
    island_id: i64,
    expected_version: Option<i64>,
    actions: &[Action],
) -> ApiResult<(u32, Value)> {
    let island = load_island(conn, world_id, island_id, false).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    if expected_version.is_some_and(|v| v != island.version) {
        return Err(state_changed());
    }
    let balance = member_balance(conn, world_id, player.id, false).await?;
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
    Ok((
        outcome.spent,
        json!({
            "expectedVersion": island.version,
            "costs": costs,
            "spent": outcome.spent,
            "balanceAfter": outcome.balance_after,
            "events": outcome.events,
        }),
    ))
}

fn purchase_error(e: RuleError) -> ApiError {
    ApiError {
        status: if e == RuleError::ListingNotFound {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        },
        code: e.code(),
        message: e.to_string(),
        index: None,
        extra: None,
    }
}

/// 预演一次购买（不加锁、不写库），规则与 `buy` 相同。返回（卖家岛编号, 预览）。
pub async fn preview_buy(
    conn: &mut PgConnection,
    world_id: i64,
    player: &Player,
    listing_id: i64,
    expected_price: u32,
) -> ApiResult<(i64, Value)> {
    type Row = (
        String,
        String,
        String,
        i32,
        i32,
        i64,
        Option<String>,
        i64,
        i64,
        String,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT l.name, l.description, l.icon, l.price, l.stock, l.version, b.name, i.id, i.owner_id, p.nickname
         FROM listings l
         JOIN buildings b ON b.id = l.shop_id
         JOIN islands i ON i.id = b.island_id
         JOIN players p ON p.id = i.owner_id
         WHERE l.id = $1 AND i.world_id = $2",
    )
    .bind(listing_id)
    .bind(world_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((
        name,
        description,
        icon,
        price,
        stock,
        version,
        shop,
        seller_island,
        seller_id,
        seller,
    )) = row
    else {
        return Err(listing_not_found());
    };
    let balance = member_balance(conn, world_id, player.id, false).await?;
    let listing = Listing {
        name: name.clone(),
        description,
        icon: parse_icon(&icon)?,
        price: price as u32,
        stock: stock as u32,
    };
    let price = town_core::trade::check_purchase(
        Some(&listing),
        balance,
        expected_price,
        seller_id == player.id,
    )
    .map_err(purchase_error)?;
    Ok((
        seller_island,
        json!({
            "listingId": listing_id,
            "listingVersion": version,
            "productName": name,
            "icon": icon,
            "shopName": shop,
            "sellerNickname": seller,
            "sellerIslandId": seller_island,
            "price": price,
            "balanceAfter": balance - price,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use town_core::contrib::{DecorRef, IconRef, UNKNOWN_ICON_STAND_IN};

    #[test]
    fn unknown_contrib_kinds_and_icons_load_leniently() {
        assert_eq!(parse_kind("tree").unwrap(), Kind::Tree);
        let crate_kind = Kind::Contrib(DecorRef::by_id("test-crate").unwrap());
        assert_eq!(parse_kind("c-test-crate").unwrap(), crate_kind);
        assert_eq!(parse_kind("c-from-future").unwrap(), Kind::UnknownDecor);
        assert!(parse_kind("castle").is_err());

        assert_eq!(parse_icon("coffee").unwrap(), Icon::Coffee);
        let star = Icon::Contrib(IconRef::by_id("test-star").unwrap());
        assert_eq!(parse_icon("c-test-star").unwrap(), star);
        assert_eq!(parse_icon("c-from-future").unwrap(), UNKNOWN_ICON_STAND_IN);
        assert!(parse_icon("teapot").is_err());
    }

    #[test]
    fn stored_kind_writes_the_external_name() {
        let crate_kind = Kind::Contrib(DecorRef::by_id("test-crate").unwrap());
        assert_eq!(stored_kind(crate_kind), "c-test-crate");
        assert_eq!(stored_kind(Kind::Lamp), "lamp");
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "未知装饰不得写入建筑表")]
    fn unknown_decor_is_never_stored() {
        stored_kind(Kind::UnknownDecor);
    }
}
