use super::*;
use crate::wonders::{Draft, not_found};

/// 这么多个不同的玩家举报、且运营还没复核过时，自动下架。
const REPORTS_TO_HIDE: i64 = 3;
const AUTO_HIDDEN_REASON: &str = "多人举报，等待运营处理";

/// 确认奇观提案后建成：锁岛 → 岛主 → 成员行与冻结 → 开关 → 按当时的状态用规则建成。
/// `draft` 须是确认时重新清洗过的。不查 expectedVersion，不写账本。
/// 出错时由调用方回滚（含先插入的那一行）。
pub(super) async fn place(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    draft: Draft,
) -> ApiResult<(Value, Changed)> {
    let island_id = draft.island_id;
    let mut island = load_island(tx, state.world_id, island_id, true).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    member_balance(tx, state.world_id, player.id, true).await?;
    ensure_not_frozen(tx, state.world_id, player.id, false).await?;
    if !state.wonders_open {
        return Err(crate::wonders::closed());
    }
    // 先插入拿到编号，规则需要它。
    let wonder_id: i64 = sqlx::query_scalar(
        "INSERT INTO wonders (world_id, island_id, author_id, title, description, model,
                              pieces, piece_height, cells, atlas)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(state.world_id)
    .bind(island_id)
    .bind(player.id)
    .bind(&draft.title)
    .bind(&draft.description)
    .bind(&draft.model)
    .bind(draft.pieces as i16)
    .bind(draft.piece_height as i16)
    .bind(sqlx::types::Json(&draft.cells))
    .bind(&draft.atlas)
    .fetch_one(&mut *tx)
    .await?;
    // 清洗已经把块数限在 1–24。
    let events =
        island
            .state
            .place_wonder(wonder_id, draft.pieces as u8, &draft.cells, draft.replaces)?;
    if let Some(old) = draft.replaces {
        crate::wonders::retire(tx, old).await?;
    }
    let version = write_events(
        tx,
        state,
        player,
        command_id,
        island_id,
        island.version,
        &events,
    )
    .await?;
    Ok((
        json!({ "wonderId": wonder_id, "version": version, "replaced": draft.replaces }),
        vec![(island_id, version)],
    ))
}

/// 岛主拆除：锁岛 → 岛主 → 成员行与冻结 → 按规则拆除。开关关着也能拆。
pub(super) async fn remove(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    command_id: i64,
    island_id: i64,
    wonder_id: i64,
) -> ApiResult<(Value, Changed)> {
    let mut island = load_island(tx, state.world_id, island_id, true).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    member_balance(tx, state.world_id, player.id, true).await?;
    ensure_not_frozen(tx, state.world_id, player.id, false).await?;
    // 规则只有「不在这座岛上」一种失败。
    let event = island
        .state
        .remove_wonder(wonder_id)
        .map_err(|_| not_found())?;
    crate::wonders::retire(tx, wonder_id).await?;
    let version = write_events(
        tx,
        state,
        player,
        command_id,
        island_id,
        island.version,
        &[event],
    )
    .await?;
    Ok((json!({ "version": version }), vec![(island_id, version)]))
}

/// 举报：记一次；够数且没复核过就下架。下架不改岛版本，但返回当前版本让打开着的页面重新拉取。
///
/// 先锁岛（与建成、拆除同一把锁），并发的举报和拆除因此排队：后到的语句看得到先到的举报。
pub(super) async fn report(
    tx: &mut PgConnection,
    state: &AppState,
    player: &Player,
    wonder_id: i64,
) -> ApiResult<(Value, Changed)> {
    member_balance(tx, state.world_id, player.id, false).await?;
    let (island_id, author_id): (i64, i64) =
        sqlx::query_as("SELECT island_id, author_id FROM wonders WHERE id = $1 AND world_id = $2")
            .bind(wonder_id)
            .bind(state.world_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(not_found)?;
    let version: i64 = sqlx::query_scalar("SELECT version FROM islands WHERE id = $1 FOR UPDATE")
        .bind(island_id)
        .fetch_one(&mut *tx)
        .await?;
    // 拿到岛锁之后再看是否还在岛上。
    sqlx::query_scalar::<_, i64>(
        "SELECT id FROM wonders WHERE id = $1 AND removed_at IS NULL FOR UPDATE",
    )
    .bind(wonder_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(not_found)?;
    if author_id == player.id {
        return Err(ApiError::bad_request("不能举报自己的奇观"));
    }
    sqlx::query(
        "INSERT INTO wonder_reports (wonder_id, reporter_id) VALUES ($1, $2)
         ON CONFLICT (wonder_id, reporter_id) DO NOTHING",
    )
    .bind(wonder_id)
    .bind(player.id)
    .execute(&mut *tx)
    .await?;
    let hidden = sqlx::query(
        "UPDATE wonders SET hidden_at = now(), hidden_reason = $2
         WHERE id = $1 AND hidden_at IS NULL AND reviewed_at IS NULL
           AND (SELECT count(*) FROM wonder_reports WHERE wonder_id = $1) >= $3",
    )
    .bind(wonder_id)
    .bind(AUTO_HIDDEN_REASON)
    .bind(REPORTS_TO_HIDE)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let changed = if hidden > 0 {
        vec![(island_id, version)]
    } else {
        Vec::new()
    };
    Ok((json!({ "reported": true }), changed))
}

/// 不加锁、不写库的预演，规则与建成相同。返回
/// `{"cells":n,"pieces":n,"bytes":n,"replacesTitle":string|null}`，不回显图集。
pub async fn preview(
    conn: &mut PgConnection,
    world_id: i64,
    player: &Player,
    draft: &Draft,
) -> ApiResult<Value> {
    let island = load_island(conn, world_id, draft.island_id, false).await?;
    if island.owner_id != player.id {
        return Err(ApiError::not_owner());
    }
    ensure_not_frozen(conn, world_id, player.id, false).await?;
    let mut state = island.state;
    // 编号只在这次预演里用；块数超出 u8 时按 0 处理，规则会拒绝。
    state.place_wonder(
        0,
        u8::try_from(draft.pieces).unwrap_or(0),
        &draft.cells,
        draft.replaces,
    )?;
    let replaces_title: Option<String> = match draft.replaces {
        Some(id) => Some(
            sqlx::query_scalar("SELECT title FROM wonders WHERE id = $1 AND island_id = $2")
                .bind(id)
                .bind(draft.island_id)
                .fetch_one(&mut *conn)
                .await?,
        ),
        None => None,
    };
    Ok(json!({
        "cells": draft.cells.len(),
        "pieces": draft.pieces,
        "bytes": draft.atlas.len(),
        "replacesTitle": replaces_title,
    }))
}
