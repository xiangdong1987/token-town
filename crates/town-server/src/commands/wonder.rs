use super::*;

/// 不加锁、不写库的预演，规则与建成相同。返回
/// `{"cells":n,"pieces":n,"bytes":n,"replacesTitle":string|null}`，不回显图集。
pub async fn preview(
    conn: &mut PgConnection,
    world_id: i64,
    player: &Player,
    draft: &crate::wonders::Draft,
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
