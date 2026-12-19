use super::*;
use town_core::design::{Edit, Target};

pub(super) async fn execute(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island_id: i64,
    expected_version: i64,
    mut edit: Edit,
) -> ApiResult<(Value, Changed)> {
    let mut island = load_island(tx, state.world_id, island_id, true).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    if island.version != expected_version {
        return Err(state_changed());
    }
    member_balance(tx, state.world_id, player.id, true).await?;
    ensure_not_frozen(tx, state.world_id, player.id, false).await?;
    if matches!(edit, Edit::Remove { .. }) {
        // 先按拆除前的生产能力结清已过轮次。
        economy::sync(tx, state, player, command_id, &mut island, None).await?;
    }
    if let Edit::Rename { name, .. } = &mut edit {
        *name = name.trim().to_owned();
    }
    let before = island.state.clone();
    island
        .state
        .redesign(&edit)
        .map_err(ApiError::bad_request)?;
    if before == island.state {
        return Err(ApiError::bad_request("改造前后没有变化"));
    }
    match &edit {
        Edit::Rename { target, name } => {
            let (epoch,now):(i64,i64)=sqlx::query_as(
                "SELECT floor(extract(epoch from epoch))::bigint, floor(extract(epoch from clock_timestamp()))::bigint FROM worlds WHERE id=$1"
            ).bind(state.world_id).fetch_one(&mut *tx).await?;
            let today = town_core::world_day(epoch, now);
            let key = match target {
                Target::Town => "town",
                Target::Shop => "shop",
                Target::Product => "product",
            };
            if island.state.design.renamed.get(key) == Some(&today) {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "RENAME_LIMIT",
                    "这个名称今天已修改，请下个世界日再试",
                ));
            }
            if *target == Target::Town
                && before.design.town_name.is_none()
                && name == &format!("{} 的岛", player.nickname)
            {
                return Err(ApiError::bad_request("名称没有变化"));
            }
            island.state.design.renamed.insert(key.into(), today);
            if *target == Target::Shop {
                sqlx::query("UPDATE buildings SET name=$1 WHERE island_id=$2 AND kind='shop'")
                    .bind(name)
                    .bind(island_id)
                    .execute(&mut *tx)
                    .await?;
            }
            if *target != Target::Town
                && let Some((id, _)) = island.listing_row
            {
                sqlx::query("UPDATE listings SET name=COALESCE($1,name), version=version+1, name_version=version+1 WHERE id=$2")
                .bind((*target==Target::Product).then_some(name)).bind(id).execute(&mut *tx).await?;
            }
        }
        Edit::Move { x, y, to: (u, v) } => {
            sqlx::query("UPDATE buildings SET x=$1,y=$2 WHERE island_id=$3 AND x=$4 AND y=$5")
                .bind(i16::from(*u))
                .bind(i16::from(*v))
                .bind(island_id)
                .bind(i16::from(*x))
                .bind(i16::from(*y))
                .execute(&mut *tx)
                .await?;
        }
        Edit::Remove { x, y } => {
            sqlx::query("DELETE FROM buildings WHERE island_id=$1 AND x=$2 AND y=$3")
                .bind(island_id)
                .bind(i16::from(*x))
                .bind(i16::from(*y))
                .execute(&mut *tx)
                .await?;
        }
        Edit::River { .. } | Edit::Pave { .. } | Edit::Paint { .. } => {}
    }
    sqlx::query("UPDATE islands SET design=$1 WHERE id=$2")
        .bind(sqlx::types::Json(&island.state.design))
        .bind(island_id)
        .execute(&mut *tx)
        .await?;
    let version = write_events(
        tx,
        state,
        player,
        command_id,
        island_id,
        island.version,
        &[EventPayload::Redesigned { edit }],
    )
    .await?;
    Ok((json!({"version":version}), vec![(island_id, version)]))
}
