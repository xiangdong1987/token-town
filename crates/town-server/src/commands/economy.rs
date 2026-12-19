//! 调用方已锁定岛并校验岛主。经营时钟、库存、账本及岛史共享同一个事务。
use super::*;
use sqlx::types::Json;
use town_core::economy::{MAX_ROUNDS, PERIOD, Resource, Warehouse};

#[derive(Deserialize)]
pub(super) struct Sale {
    resource: Resource,
    quantity: u32,
}

pub(super) async fn sync(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island: &mut LoadedIsland,
    sale: Option<Sale>,
) -> ApiResult<Value> {
    let (Json(mut warehouse), elapsed): (Json<Warehouse>, i64) = sqlx::query_as(
        "SELECT warehouse, GREATEST(0, floor(extract(epoch FROM clock_timestamp()-economy_at))::bigint)
         FROM islands WHERE id=$1"
    )
    .bind(island.id)
    .fetch_one(&mut *tx)
    .await?;
    let due = elapsed / PERIOD;
    let rounds = due.min(MAX_ROUNDS) as u32;
    let buildings: Vec<_> = island.state.buildings.iter().map(|b| b.kind).collect();
    let (stock, price) = island
        .state
        .listing
        .as_ref()
        .map_or((0, 0), |l| (l.stock, l.price));
    let report = warehouse.advance(rounds, &buildings, stock, price);
    let proceeds = if let Some(sale) = sale {
        if !warehouse.take(sale.resource, sale.quantity) {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "RESOURCE_SHORTAGE",
                "仓库数量已变化，请刷新后再试",
            ));
        }
        sale.quantity * sale.resource.value()
    } else {
        0
    };
    if due > 0 || proceeds > 0 {
        // 超过上限的旧轮次直接丢弃，保留不足一轮的余数。
        sqlx::query(
            "UPDATE islands SET warehouse=$1, economy_at=economy_at + $2 * interval '1 second'
             WHERE id=$3",
        )
        .bind(Json(&warehouse))
        .bind(due * PERIOD)
        .bind(island.id)
        .execute(&mut *tx)
        .await?;
    }
    let mut balance = member_balance(tx, state.world_id, player.id, true).await?;
    for (income, reason) in [(report.income, "npc"), (proceeds, "market")] {
        if income == 0 {
            continue;
        }
        balance += income;
        sqlx::query("UPDATE memberships SET balance=balance+$1 WHERE world_id=$2 AND player_id=$3")
            .bind(income as i32)
            .bind(state.world_id)
            .bind(player.id)
            .execute(&mut *tx)
            .await?;
        write_ledger(
            tx,
            state,
            player.id,
            command_id,
            income as i32,
            reason,
            balance,
        )
        .await?;
    }
    if report.shop > 0 {
        let remaining = stock - report.shop;
        let (id, version) = island.listing_row.ok_or_else(listing_not_found)?;
        sqlx::query("UPDATE listings SET stock=$1, version=version+1 WHERE id=$2")
            .bind(remaining as i32)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        island.listing_row = Some((id, version + 1));
        if let Some(l) = island.state.listing.as_mut() {
            l.stock = remaining
        }
        island.version = write_events(
            tx,
            state,
            player,
            command_id,
            island.id,
            island.version,
            &[EventPayload::NpcSale {
                quantity: report.shop,
                price,
                stock: remaining,
            }],
        )
        .await?;
    }
    Ok(
        json!({"warehouse":warehouse,"rounds":rounds,"capped":due>MAX_ROUNDS,
        "nextIn":PERIOD-elapsed%PERIOD,"balance":balance,"report":report,"proceeds":proceeds,
        "version":island.version,"capacity":town_core::economy::CAP,"budget":town_core::economy::BUDGET,
        "prices":Resource::prices()}),
    )
}
