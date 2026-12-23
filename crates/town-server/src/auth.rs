//! 邀请码与会话。只保存随机密钥的摘要。

use axum::http::StatusCode;
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

use crate::AppState;
use crate::error::{ApiError, ApiResult};

pub const SESSION_COOKIE: &str = "town_session";
const SESSION_DAYS: i32 = 30;
const INVITE_DAYS: i32 = 7;
const NICKNAME_MAX_CHARS: usize = 16;

/// 已登录的玩家。
pub struct Player {
    pub id: i64,
    pub nickname: String,
}

pub fn random_token() -> String {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).expect("系统随机数不可用");
    hex::encode(buf)
}

pub fn digest(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

/// 在默认世界生成一次性邀请码（7 天有效），返回明文，只出现这一次。
pub async fn create_invites(pool: &PgPool, count: usize) -> Result<Vec<String>, sqlx::Error> {
    let mut codes = Vec::with_capacity(count);
    for _ in 0..count {
        let code = random_token();
        sqlx::query(
            "INSERT INTO invites (world_id, code_hash, expires_at)
             SELECT id, $1, now() + make_interval(days => $2) FROM worlds WHERE name = 'default'",
        )
        .bind(digest(&code))
        .bind(INVITE_DAYS)
        .execute(pool)
        .await?;
        codes.push(code);
    }
    Ok(codes)
}

pub fn clean_nickname(raw: &str) -> ApiResult<String> {
    let n = raw.trim();
    if n.is_empty() || n.chars().count() > NICKNAME_MAX_CHARS || n.chars().any(char::is_control) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_TEXT",
            "昵称需为 1–16 个字符",
        ));
    }
    Ok(n.to_owned())
}

/// 兑换邀请码：建玩家、建会话。返回玩家与会话 cookie。
pub async fn redeem(
    state: &AppState,
    code: &str,
    nickname: &str,
) -> ApiResult<(Player, Cookie<'static>)> {
    let nickname = clean_nickname(nickname)?;
    let mut tx = state.pool.begin().await?;
    let player = redeem_in(&mut tx, state.world_id, code, nickname).await?;
    let cookie = issue_session(&mut tx, player.id).await?;
    tx.commit().await?;
    Ok((player, cookie))
}

fn invite_invalid() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "INVITE_INVALID",
        "邀请码无效、已使用或已过期",
    )
}

/// 在调用方事务里兑换邀请码并建玩家（昵称须已经过 [`clean_nickname`]）。邀请码无效时返回
/// 403 `INVITE_INVALID`。调用方后续步骤失败时回滚事务，邀请码就不会被消耗。
pub async fn redeem_in(
    conn: &mut PgConnection,
    world_id: i64,
    code: &str,
    nickname: String,
) -> ApiResult<Player> {
    let invite: Option<i64> = sqlx::query_scalar(
        "UPDATE invites SET redeemed_at = now()
         WHERE code_hash = $1 AND redeemed_at IS NULL AND expires_at > now() AND world_id = $2
         RETURNING id",
    )
    .bind(digest(code))
    .bind(world_id)
    .fetch_optional(&mut *conn)
    .await?;
    let invite_id = invite.ok_or_else(invite_invalid)?;
    let player = create_player_in(&mut *conn, nickname).await?;
    sqlx::query("UPDATE invites SET redeemed_by = $1 WHERE id = $2")
        .bind(player.id)
        .bind(invite_id)
        .execute(&mut *conn)
        .await?;
    Ok(player)
}

/// 在调用方事务里建玩家（昵称须已经过 [`clean_nickname`]）。邀请码入驻与开放注册共用。
pub async fn create_player_in(conn: &mut PgConnection, nickname: String) -> ApiResult<Player> {
    let id: i64 = sqlx::query_scalar("INSERT INTO players (nickname) VALUES ($1) RETURNING id")
        .bind(&nickname)
        .fetch_one(&mut *conn)
        .await?;
    Ok(Player { id, nickname })
}

/// 只检查邀请码当前是否可用，不消耗。用于 GitHub 入驻发起前提早报错。
pub async fn check_invite(pool: &PgPool, world_id: i64, code: &str) -> ApiResult<()> {
    let ok: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM invites
         WHERE code_hash = $1 AND redeemed_at IS NULL AND expires_at > now() AND world_id = $2)",
    )
    .bind(digest(code))
    .bind(world_id)
    .fetch_one(pool)
    .await?;
    if ok { Ok(()) } else { Err(invite_invalid()) }
}

/// 为玩家新建一个 30 天的会话，返回会话 cookie。可在调用方的事务里执行，随事务一起提交或回滚。
pub async fn issue_session(
    conn: &mut PgConnection,
    player_id: i64,
) -> Result<Cookie<'static>, sqlx::Error> {
    let token = random_token();
    sqlx::query(
        "INSERT INTO sessions (player_id, token_hash, expires_at)
         VALUES ($1, $2, now() + make_interval(days => $3))",
    )
    .bind(player_id)
    .bind(digest(&token))
    .bind(SESSION_DAYS)
    .execute(conn)
    .await?;
    Ok(session_cookie(token))
}

fn session_cookie(token: String) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, token))
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/")
        // 与服务器端会话同为 30 天；不设的话浏览器关掉就丢了登录，而目前没有重新登录的入口。
        .max_age(time::Duration::days(i64::from(SESSION_DAYS)))
        .build()
}

/// 从会话 cookie 解析当前玩家。由 `agent::current_caller` 与 `auth_github`（浏览器跳转，不涉及 agent 令牌）调用；普通处理函数用 `agent` 里的提取器。
pub(crate) async fn current(state: &AppState, jar: &CookieJar) -> ApiResult<Player> {
    current_opt(state, jar)
        .await?
        .ok_or_else(ApiError::unauthorized)
}

/// 会话 cookie 对应的玩家；没有 cookie 或会话已失效时返回 None（游客）。
pub(crate) async fn current_opt(state: &AppState, jar: &CookieJar) -> ApiResult<Option<Player>> {
    let Some(token) = jar.get(SESSION_COOKIE) else {
        return Ok(None);
    };
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT p.id, p.nickname FROM sessions s JOIN players p ON p.id = s.player_id
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now()",
    )
    .bind(digest(token.value()))
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(|(id, nickname)| Player { id, nickname }))
}

pub async fn logout(state: &AppState, jar: CookieJar) -> ApiResult<CookieJar> {
    if let Some(token) = jar.get(SESSION_COOKIE) {
        sqlx::query("UPDATE sessions SET revoked_at = now() WHERE token_hash = $1")
            .bind(digest(token.value()))
            .execute(&state.pool)
            .await?;
    }
    Ok(jar.remove(Cookie::build(SESSION_COOKIE).path("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_cookie_outlives_the_browser() {
        let c = session_cookie("t".into());
        assert_eq!(c.max_age(), Some(time::Duration::days(30)));
        assert_eq!(c.http_only(), Some(true));
        assert_eq!(c.path(), Some("/"));
    }
}
