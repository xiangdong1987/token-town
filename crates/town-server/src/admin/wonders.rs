//! 后台查看奇观：列表与拼合效果图。两种角色都能看；下架与恢复走 [`super::actions`]。
//! 运营看到的是原文和原图，不受下架影响。

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::{Value, json};
use town_core::wonder::Cell;

use super::auth::Admin;
use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::wonders::not_found;

const PAGE_WONDERS: i64 = 50;

#[derive(Deserialize)]
pub(super) struct ListQuery {
    filter: Option<String>,
    /// 只取编号小于它的记录（翻页）。
    before: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    island_id: i64,
    author_id: i64,
    nickname: String,
    title: String,
    description: String,
    model: String,
    pieces: i16,
    cells: i32,
    reports: i64,
    state: String,
    hidden_reason: Option<String>,
    reviewed: bool,
    created_at: String,
    removed_at: Option<String>,
    purge_after: Option<String>,
}

fn row_json(r: Row) -> Value {
    json!({
        "id": r.id,
        "islandId": r.island_id,
        "owner": { "id": r.author_id, "nickname": r.nickname },
        "title": r.title,
        "description": r.description,
        "model": r.model,
        "pieces": r.pieces,
        "cells": r.cells,
        "reports": r.reports,
        "state": r.state,
        "hiddenReason": r.hidden_reason,
        "reviewed": r.reviewed,
        "createdAt": r.created_at,
        "removedAt": r.removed_at,
        "purgeAfter": r.purge_after,
    })
}

/// 奇观列表，新的在前。已拆除的只在图集还没清掉时出现。
pub(super) async fn list(
    _: Admin,
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let filter = q.filter.as_deref().unwrap_or("all");
    if !matches!(filter, "all" | "reported" | "hidden") {
        return Err(ApiError::bad_request(
            "filter 只能是 all、reported 或 hidden",
        ));
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT w.id, w.island_id, w.author_id, p.nickname, w.title, w.description, w.model,
                w.pieces, jsonb_array_length(w.cells) AS cells, r.reports,
                CASE WHEN w.removed_at IS NOT NULL THEN 'removed'
                     WHEN w.hidden_at IS NOT NULL THEN 'hidden'
                     ELSE 'live' END AS state,
                w.hidden_reason, w.reviewed_at IS NOT NULL AS reviewed,
                to_char(w.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(w.removed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS removed_at,
                to_char(w.purge_after AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS purge_after
         FROM wonders w
         JOIN players p ON p.id = w.author_id
         CROSS JOIN LATERAL
             (SELECT count(*) AS reports FROM wonder_reports WHERE wonder_id = w.id) r
         WHERE w.world_id = $1 AND (w.removed_at IS NULL OR w.atlas IS NOT NULL)
           AND ($2 <> 'reported' OR r.reports > 0)
           AND ($2 <> 'hidden' OR w.hidden_at IS NOT NULL)
           AND ($3::BIGINT IS NULL OR w.id < $3)
         ORDER BY w.id DESC LIMIT $4",
    )
    .bind(state.world_id)
    .bind(filter)
    .bind(q.before)
    .bind(PAGE_WONDERS)
    .fetch_all(&state.pool)
    .await?;
    let next = (rows.len() as i64 == PAGE_WONDERS)
        .then(|| rows.last().map(|r| r.id))
        .flatten();
    let wonders: Vec<Value> = rows.into_iter().map(row_json).collect();
    Ok(Json(json!({ "wonders": wonders, "nextBefore": next })))
}

/// 拼好的效果图（存着的图集按占格叠在草地上）。图集已清掉返回 404。
pub(super) async fn preview(
    _: Admin,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    let (pieces, height, cells, atlas): (i16, i16, sqlx::types::Json<Vec<Cell>>, Vec<u8>) =
        sqlx::query_as(
            "SELECT pieces, piece_height, cells, atlas FROM wonders
             WHERE id = $1 AND world_id = $2 AND atlas IS NOT NULL",
        )
        .bind(id)
        .bind(state.world_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(not_found)?;
    let png = town_assets::render_wonder(&atlas, pieces as u32, height as u32, &cells.0)
        .ok_or_else(not_found)?;
    let headers = [
        (header::CONTENT_TYPE, "image/png"),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((StatusCode::OK, headers, png))
}
