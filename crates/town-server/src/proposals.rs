//! AI 提案：AI 只能提交，只有登录本人能在网页确认或拒绝。
//!
//! - 提交（只限 propose 范围的 Bearer）：服务器按规则预演，保存 payload、摘要与预览；不扣钱、不占库存。
//!   种类：apply（建造 / 经营批次，带 maxSpend）、buy（一次购买）、note（岛主手记）、
//!   redesign（一次布局改造：搬迁、拆除、铺装、换色、改河道、改名）、artifact（发布一份作品到工作室展位，
//!   确认时不走 /commands，而是由 [`artifacts::publish`] 锁 岛 → 展位行 后替换展品；正文只给本人会话看，
//!   提案处理或过期后即清掉）、wonder（岛上奇观，见 [`wonders`]；开关打开才收，图集和作品正文一样处理；
//!   不带 expectedVersion，确认时按当时的状态重新检查）。
//!   预演失败返回规则错误码且不建提案。5 分钟到期，每人最多 3 个待确认。
//! - 确认（只限会话）：锁提案行，依次检查 待确认 → 未过期 → 凭据仍有效 → 摘要一致（存的 payload 重算
//!   的摘要等于存的摘要，也等于网页提交的摘要），然后在保存点里以幂等键 `proposal:<id>` 走与 /commands
//!   相同的执行路径（[`commands::run`]），执行恰好一次；apply 在释放保存点前复核实际花费 ≤ maxSpend。执行的业务失败回滚保存点，提案置 failed 并记原因。
//! - 锁顺序：提案行 → 岛 → 展位行 → 成员 → 商品。提案行总是最先锁；没有路径在持有岛锁之后再锁提案。
//!   撤销凭据是 凭据行 → 提案行；确认只读凭据不锁它，因此不成环。
//! - 通知（SSE `proposal`）只在提交成功后发送，只推给提案的主人。

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Acquire;
use town_core::design::Edit;
use town_core::island::Action;
use town_core::wonder::Cell;

use crate::agent::{self, Caller, Proposer, Reader, Session};
use crate::artifacts;
use crate::auth::Player;
use crate::commands::{self, PROPOSAL_KEY_PREFIX};
use crate::error::{ApiError, ApiResult};
use crate::wonders;
use crate::{AppState, Notice, ProposalChanged};

const MAX_PENDING: i64 = 3;
const PAGE_PROPOSALS: i64 = 50;

/// 提案内容。存库的 payload 就是它重新序列化的结果（未知字段一律拒绝）。
#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Body {
    Apply {
        island_id: i64,
        expected_version: i64,
        max_spend: u32,
        actions: Vec<Action>,
    },
    Buy {
        listing_id: i64,
        expected_price: u32,
    },
    /// 岛主手记（例如 AI 写的开张故事），确认后以玩家本人名义写入。
    Note {
        island_id: i64,
        about_seq: i64,
        text: String,
    },
    /// 一次布局改造，确认后走与网页改造相同的路径（拆除先结算产出、改名受每日额度限制）。
    Redesign {
        island_id: i64,
        expected_version: i64,
        edit: Edit,
    },
    /// 发布一份作品到岛上工作室展位（见 [`artifacts`]）。确认时不走 /commands，
    /// 而是在同一保存点里锁 岛 → 展位行 后替换展品；正文不进岛史、账本与通知。
    Artifact {
        island_id: i64,
        expected_version: i64,
        expected_revision: i64,
        title: String,
        #[serde(default)]
        description: String,
        format: artifacts::Format,
        content: String,
    },
    /// 建一件岛上奇观（见 [`wonders`]）。content 是图集 PNG 的 base64；不带 expectedVersion。
    Wonder {
        island_id: i64,
        title: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        model: String,
        pieces: u32,
        piece_height: u32,
        content: String,
        cells: Vec<Cell>,
        /// 用这件换掉本岛现有的哪一件。
        #[serde(default)]
        replaces: Option<i64>,
    },
}

impl Body {
    fn kind(&self) -> &'static str {
        match self {
            Body::Apply { .. } => "apply",
            Body::Buy { .. } => "buy",
            Body::Note { .. } => "note",
            Body::Redesign { .. } => "redesign",
            Body::Artifact { .. } => "artifact",
            Body::Wonder { .. } => "wonder",
        }
    }

    /// 确认时复核：apply 实际花费不得超过 maxSpend（结果里缺少花费时按超出处理）。
    fn over_budget(&self, result: &Value) -> Option<ApiError> {
        let Body::Apply { max_spend, .. } = self else {
            return None;
        };
        let spent = result["spent"].as_u64().unwrap_or(u64::MAX);
        (spent > u64::from(*max_spend)).then(|| over_max_spend(spent, *max_spend))
    }

    /// 确认时交给 /commands 执行路径的命令。
    fn command(&self) -> Value {
        match self {
            Body::Apply {
                island_id,
                expected_version,
                actions,
                ..
            } => json!({
                "type": "apply",
                "islandId": island_id,
                "expectedVersion": expected_version,
                "actions": actions,
            }),
            // 确认时从保存的预览填入商品版本，防止改名后按旧报价成交。
            Body::Buy {
                listing_id,
                expected_price,
            } => json!({
                "type": "buy",
                "listingId": listing_id,
                "expectedListingVersion": 0,
                "expectedPrice": expected_price,
            }),
            Body::Note {
                island_id,
                about_seq,
                text,
            } => json!({
                "type": "write_note",
                "islandId": island_id,
                "aboutSeq": about_seq,
                "text": text,
            }),
            Body::Redesign {
                island_id,
                expected_version,
                edit,
            } => json!({
                "type": "redesign",
                "islandId": island_id,
                "expectedVersion": expected_version,
                "edit": edit,
            }),
            // 作品不经过 /commands，确认时直接调用 artifacts::publish。
            Body::Artifact { .. } => Value::Null,
            Body::Wonder {
                island_id,
                title,
                description,
                model,
                pieces,
                piece_height,
                content,
                cells,
                replaces,
            } => json!({
                "type": "place_wonder",
                "islandId": island_id,
                "title": title,
                "description": description,
                "model": model,
                "pieces": pieces,
                "pieceHeight": piece_height,
                "content": content,
                "cells": cells,
                "replaces": replaces,
            }),
        }
    }
}

/// 不能回显作品正文的场合（AI 读取提案、格式错误信息）用的通用说明。
const ARTIFACT_FORMAT_HINT: &str = "作品提案格式错误：需要 {kind:\"artifact\", islandId, expectedVersion, expectedRevision, title, description, format: png|markdown|html, content}";

/// 同上，奇观提案用。
const WONDER_FORMAT_HINT: &str = "奇观提案格式错误：需要 {kind:\"wonder\", islandId, title, description, model, pieces, pieceHeight, content, cells: [[列, 行, 块号]], replaces}";

/// 去掉提案 JSON 里作品、奇观的正文（AI 读取提案时用；工具返回不得回显文件内容）。
fn strip_content(proposal: &mut Value) {
    if matches!(proposal["kind"].as_str(), Some("artifact" | "wonder"))
        && let Some(p) = proposal["payload"].as_object_mut()
    {
        p.remove("content");
    }
}

/// 提交成功后通知提案主人；没有订阅者时 send 报错，忽略即可。
pub fn notify(state: &AppState, player_id: i64, proposal_id: i64, status: &'static str) {
    let _ = state.events.send(Notice::Proposal(ProposalChanged {
        world_id: state.world_id,
        player_id,
        proposal_id,
        status,
    }));
}

fn over_max_spend(spent: u64, max_spend: u32) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "OVER_MAX_SPEND",
        format!("需要花费 {spent}，超过上限 {max_spend}"),
    )
}

fn not_found() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "PROPOSAL_NOT_FOUND",
        "找不到这个提案",
    )
}

fn not_pending() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "PROPOSAL_NOT_PENDING",
        "这个提案已处理",
    )
}

fn expired() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "PROPOSAL_EXPIRED",
        "提案已过期，请让 AI 重新提案",
    )
}

/// 确认时凭据已撤销 / 过期。用 409 而不是 401：浏览器会话本身仍然有效。
fn grant_gone() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "AGENT_TOKEN_INVALID",
        "提交这个提案的 AI 凭据已撤销或过期",
    )
}

/// 提交提案。预演失败、超出 maxSpend、待确认已满都不建提案。
pub async fn create(
    State(state): State<AppState>,
    Proposer { player, grant_id }: Proposer,
    Json(raw): Json<Value>,
) -> ApiResult<Json<Value>> {
    // 作品和奇观提案的格式错误不带 serde 的原文，避免把文件内容回显给 AI。
    let format_hint = match raw["kind"].as_str() {
        Some("artifact") => Some(ARTIFACT_FORMAT_HINT),
        Some("wonder") => Some(WONDER_FORMAT_HINT),
        _ => None,
    };
    let mut body: Body = serde_json::from_value(raw).map_err(|e| {
        ApiError::bad_request(match format_hint {
            Some(hint) => hint.to_owned(),
            None => format!("提案格式错误：{e}"),
        })
    })?;
    if matches!(body, Body::Wonder { .. }) && !state.wonders_open {
        return Err(wonders::closed());
    }
    // 作品和奇观先做纯内容校验并规范化（文字去空白、PNG 去元数据），存库与摘要都基于规范化后的内容。
    let mut artifact_bytes = 0;
    let mut wonder_draft = None;
    match &mut body {
        Body::Artifact {
            title,
            description,
            format,
            content,
            ..
        } => artifact_bytes = artifacts::sanitize(title, description, *format, content)?,
        Body::Wonder {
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
            let draft = wonders::sanitize(
                *island_id,
                title,
                description,
                model,
                *pieces,
                *piece_height,
                content,
                cells,
                *replaces,
            )?;
            title.clone_from(&draft.title);
            description.clone_from(&draft.description);
            model.clone_from(&draft.model);
            *content = STANDARD.encode(&draft.atlas);
            wonder_draft = Some(draft);
        }
        _ => {}
    }
    let payload = serde_json::to_value(&body).map_err(|e| ApiError::bad_request(e.to_string()))?;
    if format_hint.is_some() {
        // 顺带清掉已处理 / 已过期提案的正文；失败不影响本次提交。
        let _ = artifacts::purge_drafts(&state.pool).await;
    }

    let mut tx = state.pool.begin().await?;
    // 凭据加共享锁：与撤销（更新凭据行）串行，撤销之后不会再冒出属于它的待确认提案。
    let live: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM agent_grants
         WHERE id = $1 AND revoked_at IS NULL AND expires_at > now() FOR SHARE",
    )
    .bind(grant_id)
    .fetch_optional(&mut *tx)
    .await?;
    live.ok_or_else(agent::token_invalid)?;
    // 同一玩家的提交串行，保证待确认上限。咨询锁不涉及任何行，不影响锁顺序。
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('proposals:' || $1::text, 0))")
        .bind(player.id)
        .execute(&mut *tx)
        .await?;
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM proposals
         WHERE world_id = $1 AND player_id = $2 AND status = 'pending' AND expires_at > now()",
    )
    .bind(state.world_id)
    .bind(player.id)
    .fetch_one(&mut *tx)
    .await?;
    if pending >= MAX_PENDING {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "TOO_MANY_PROPOSALS",
            "待确认的提案已有 3 个，请先处理",
        ));
    }

    let (island_id, preview) = match &body {
        Body::Apply {
            island_id,
            expected_version,
            max_spend,
            actions,
        } => {
            let (spent, preview) = commands::preview_apply(
                &mut tx,
                state.world_id,
                &player,
                *island_id,
                Some(*expected_version),
                actions,
            )
            .await?;
            if spent > *max_spend {
                return Err(over_max_spend(u64::from(spent), *max_spend));
            }
            (*island_id, preview)
        }
        Body::Buy {
            listing_id,
            expected_price,
        } => {
            commands::preview_buy(
                &mut tx,
                state.world_id,
                &player,
                *listing_id,
                *expected_price,
            )
            .await?
        }
        Body::Note {
            island_id,
            about_seq,
            text,
        } => {
            let preview = commands::preview_note(
                &mut tx,
                state.world_id,
                &player,
                *island_id,
                *about_seq,
                text,
            )
            .await?;
            (*island_id, preview)
        }
        Body::Redesign {
            island_id,
            expected_version,
            edit,
        } => {
            let preview = commands::preview_redesign(
                &mut tx,
                state.world_id,
                &player,
                *island_id,
                *expected_version,
                edit.clone(),
            )
            .await?;
            (*island_id, preview)
        }
        Body::Artifact {
            island_id,
            expected_version,
            expected_revision,
            ..
        } => {
            let preview = artifacts::preview(
                &mut tx,
                state.world_id,
                &player,
                *island_id,
                *expected_version,
                *expected_revision,
                artifact_bytes,
            )
            .await?;
            (*island_id, preview)
        }
        Body::Wonder { island_id, .. } => {
            let draft = wonder_draft.as_ref().expect("奇观提案在上面已生成草稿");
            let preview = commands::preview_wonder(&mut tx, state.world_id, &player, draft).await?;
            (*island_id, preview)
        }
    };

    // 摘要由数据库对所存 JSONB 的规范文本计算，确认时用同一表达式重算。
    let (id, digest, expires_at): (i64, String, String) = sqlx::query_as(
        "INSERT INTO proposals (world_id, player_id, grant_id, kind, island_id, payload, digest, preview)
         VALUES ($1, $2, $3, $4, $5, $6, sha256(convert_to($6::jsonb::text, 'UTF8')), $7)
         RETURNING id, encode(digest, 'hex'),
                   to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .bind(state.world_id)
    .bind(player.id)
    .bind(grant_id)
    .bind(body.kind())
    .bind(island_id)
    .bind(&payload)
    .bind(&preview)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    notify(&state, player.id, id, "pending");
    Ok(Json(json!({
        "id": id,
        "status": "pending",
        "expiresAt": expires_at,
        "digest": digest,
        "preview": preview,
    })))
}

/// 提案列；status 为有效状态（已过期但未处理的 pending 显示为 expired）。
const COLUMNS: &str =
    "p.id, p.kind, q.status, p.island_id, p.payload, encode(p.digest, 'hex'), p.preview,
    p.result, g.id, g.label,
    to_char(p.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
    to_char(p.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
    to_char(p.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

/// 本世界、本玩家的提案，附有效状态。
const FROM: &str = "FROM proposals p
    JOIN agent_grants g ON g.id = p.grant_id
    CROSS JOIN LATERAL (SELECT CASE WHEN p.status = 'pending' AND p.expires_at <= now()
                                    THEN 'expired' ELSE p.status END AS status) q
    WHERE p.world_id = $1 AND p.player_id = $2";

type Row = (
    i64,
    String,
    String,
    i64,
    Value,
    String,
    Value,
    Option<Value>,
    i64,
    String,
    String,
    String,
    Option<String>,
);

fn row_json(
    (
        id,
        kind,
        status,
        island_id,
        payload,
        digest,
        preview,
        result,
        grant_id,
        label,
        created,
        expires,
        decided,
    ): Row,
) -> Value {
    json!({
        "id": id,
        "kind": kind,
        "status": status,
        "islandId": island_id,
        "payload": payload,
        "digest": digest,
        "preview": preview,
        "result": result,
        "grant": { "id": grant_id, "label": label },
        "createdAt": created,
        "expiresAt": expires,
        "decidedAt": decided,
    })
}

/// 查看一个提案：本人会话或本人 Bearer；别人的一律 404。
pub async fn get(
    State(state): State<AppState>,
    Reader(caller): Reader,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} {FROM} AND p.id = $3"
    )))
    .bind(state.world_id)
    .bind(caller.player().id)
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let mut out = row_json(row.ok_or_else(not_found)?);
    // 草稿正文只给本人会话（网页预览）；AI 读取时去掉。
    if matches!(caller, Caller::Agent { .. }) {
        strip_content(&mut out);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct ListQuery {
    status: Option<String>,
}

/// 本人的提案，最新的在前，最多 50 个；`?status=pending` 只列仍可确认的。只限会话。
pub async fn list(
    State(state): State<AppState>,
    Session(player): Session,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    const STATUSES: [&str; 6] = [
        "pending",
        "confirmed",
        "rejected",
        "expired",
        "revoked",
        "failed",
    ];
    if let Some(s) = &q.status
        && !STATUSES.contains(&s.as_str())
    {
        return Err(ApiError::bad_request("未知的提案状态"));
    }
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} {FROM} AND ($3::TEXT IS NULL OR q.status = $3)
         ORDER BY p.id DESC LIMIT $4"
    )))
    .bind(state.world_id)
    .bind(player.id)
    .bind(q.status)
    .bind(PAGE_PROPOSALS)
    .fetch_all(&state.pool)
    .await?;
    let items: Vec<Value> = rows.into_iter().map(row_json).collect();
    Ok(Json(json!({ "items": items })))
}

/// 锁住的提案行：状态、是否已到期、payload、摘要（十六进制）、摘要是否与 payload 相符、凭据是否仍有效。
/// oauth 连接看连接是否有效（访问令牌过期但连接还在时，提案仍可确认），手动凭据看 expires_at。
type Locked = (String, bool, Value, String, bool, bool);

/// 锁本人的提案行（提案总是第一把锁）。别人的或不存在 → 404。
async fn lock(
    tx: &mut sqlx::PgConnection,
    world_id: i64,
    player: &Player,
    id: i64,
) -> ApiResult<Locked> {
    let row: Option<Locked> = sqlx::query_as(
        "SELECT p.status, p.expires_at <= now(), p.payload, encode(p.digest, 'hex'),
                p.digest = sha256(convert_to(p.payload::text, 'UTF8')),
                g.revoked_at IS NULL AND COALESCE(g.connection_expires_at, g.expires_at) > now()
         FROM proposals p JOIN agent_grants g ON g.id = p.grant_id
         WHERE p.id = $1 AND p.world_id = $2 AND p.player_id = $3
         FOR UPDATE OF p",
    )
    .bind(id)
    .bind(world_id)
    .bind(player.id)
    .fetch_optional(&mut *tx)
    .await?;
    row.ok_or_else(not_found)
}

async fn set_status(
    tx: &mut sqlx::PgConnection,
    id: i64,
    status: &str,
    result: Option<&Value>,
) -> ApiResult<()> {
    // 作品、奇观提案一经处理即清掉正文（已发布的正文在展位行 / 奇观行里）。
    sqlx::query(
        "UPDATE proposals SET status = $1, decided_at = now(), result = $2,
                payload = CASE WHEN kind IN ('artifact', 'wonder') THEN payload - 'content' ELSE payload END
         WHERE id = $3",
    )
    .bind(status)
    .bind(result)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmBody {
    digest: String,
}

/// 确认：只限本人会话。重验后执行提案内容，恰好一次。
pub async fn confirm(
    State(state): State<AppState>,
    Session(player): Session,
    Path(id): Path<i64>,
    Json(body): Json<ConfirmBody>,
) -> ApiResult<Json<Value>> {
    let mut tx = state.pool.begin().await?;
    let (status, is_expired, payload, digest, intact, grant_ok) =
        lock(&mut tx, state.world_id, &player, id).await?;
    match status.as_str() {
        "pending" => {}
        "revoked" => return Err(grant_gone()),
        _ => return Err(not_pending()),
    }
    if is_expired {
        set_status(&mut tx, id, "expired", None).await?;
        tx.commit().await?;
        notify(&state, player.id, id, "expired");
        return Err(expired());
    }
    if !grant_ok {
        set_status(&mut tx, id, "revoked", None).await?;
        tx.commit().await?;
        notify(&state, player.id, id, "revoked");
        return Err(grant_gone());
    }
    if !intact || !body.digest.eq_ignore_ascii_case(&digest) {
        // 不改任何东西（事务随返回回滚）。
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "DIGEST_MISMATCH",
            "提案内容与所确认的不一致",
        ));
    }
    let proposal: Body = serde_json::from_value(payload).map_err(|_| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "提案数据损坏",
        )
    })?;

    // 在保存点里执行：业务失败只回滚执行部分，提案行锁一直持有，再在同一事务里记 failed。
    let key = format!("{PROPOSAL_KEY_PREFIX}{id}");
    let mut sp = (&mut *tx).begin().await?;
    // 释放保存点之前复核花费上限；超出与其他业务失败一样回滚执行部分。
    let mut command = proposal.command();
    if matches!(proposal, Body::Buy { .. }) {
        let preview: Value = sqlx::query_scalar("SELECT preview FROM proposals WHERE id=$1")
            .bind(id)
            .fetch_one(&mut *sp)
            .await?;
        command["expectedListingVersion"] = preview["listingVersion"].clone();
    }
    let outcome = if let Body::Artifact {
        island_id,
        expected_version,
        expected_revision,
        title,
        description,
        format,
        content,
    } = &proposal
    {
        // 作品：锁 岛 → 展位行，重验后替换展品；提案行锁保证同一提案只发布一次。
        let draft = artifacts::Draft {
            island_id: *island_id,
            expected_version: *expected_version,
            expected_revision: *expected_revision,
            title,
            description,
            format: *format,
            content,
        };
        artifacts::publish(&mut sp, state.world_id, &player, draft).await
    } else {
        match commands::run(&mut sp, &state, &player, &key, command).await {
            Ok((result, _)) if let Some(e) = proposal.over_budget(&result) => Err(e),
            other => other,
        }
    };
    match outcome {
        Ok((result, changed)) => {
            sp.commit().await?;
            set_status(&mut tx, id, "confirmed", Some(&result)).await?;
            tx.commit().await?;
            commands::notify_islands(&state, &changed);
            notify(&state, player.id, id, "confirmed");
            Ok(Json(json!({ "status": "confirmed", "result": result })))
        }
        Err(e) if e.status.is_client_error() => {
            sp.rollback().await?;
            let reason = json!({ "code": e.code, "message": e.message, "index": e.index });
            set_status(&mut tx, id, "failed", Some(&reason)).await?;
            tx.commit().await?;
            notify(&state, player.id, id, "failed");
            Err(e)
        }
        // 服务端错误：整个事务回滚，提案保持待确认。
        Err(e) => Err(e),
    }
}

/// 拒绝：只限本人会话。不产生任何经济影响。
pub async fn reject(
    State(state): State<AppState>,
    Session(player): Session,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let mut tx = state.pool.begin().await?;
    let (status, is_expired, ..) = lock(&mut tx, state.world_id, &player, id).await?;
    if status != "pending" {
        return Err(not_pending());
    }
    let (new_status, out) = if is_expired {
        ("expired", Err(expired()))
    } else {
        ("rejected", Ok(Json(json!({ "status": "rejected" }))))
    };
    set_status(&mut tx, id, new_status, None).await?;
    tx.commit().await?;
    notify(&state, player.id, id, new_status);
    out
}
