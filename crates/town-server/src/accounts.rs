//! 账号：外部身份绑定（本期只有 GitHub）与运营一次性登录链接。
//!
//! 绑定表一个提供方账号只对应一个玩家，一个玩家在每个提供方只绑一个账号。
//! 登录链接只存令牌摘要，15 分钟过期，用一次作废。

use std::fmt;

use axum::http::StatusCode;
use axum_extra::extract::cookie::Cookie;
use sqlx::{PgConnection, PgPool};

use crate::auth::{self, Player, digest, random_token};
use crate::error::{ApiError, ApiResult};

pub const GITHUB: &str = "github";
const LOGIN_LINK_MINUTES: i32 = 15;
const DEFAULT_GITHUB_OAUTH_BASE: &str = "https://github.com";
pub const DEFAULT_GITHUB_API_BASE: &str = "https://api.github.com";

/// GitHub OAuth App 配置。`client_id` 或 `client_secret` 缺失时整个 GitHub 登录不启用。
#[derive(Clone)]
pub struct GithubConfig {
    pub client_id: String,
    pub client_secret: String,
    /// 授权页与换令牌的基址，默认 `https://github.com`。
    pub oauth_base: String,
    /// 读取用户的 API 基址，默认 `https://api.github.com`。
    pub api_base: String,
    /// `<TOWN_PUBLIC_URL>/auth/github/callback`。
    pub callback_url: String,
}

impl GithubConfig {
    /// 从环境变量构造：`TOWN_GITHUB_CLIENT_ID`、`TOWN_GITHUB_CLIENT_SECRET`（缺任一项返回 None）、
    /// `TOWN_GITHUB_OAUTH_BASE`、`TOWN_GITHUB_API_BASE`。`public_url` 为 `TOWN_PUBLIC_URL`。
    pub fn from_env(public_url: &str) -> Option<Self> {
        Self::from_lookup(|name| std::env::var(name).ok(), public_url)
    }

    /// 同 [`Self::from_env`]，变量由 `lookup` 提供；空字符串视为缺失。
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>, public_url: &str) -> Option<Self> {
        let get = |name: &str| lookup(name).filter(|v| !v.trim().is_empty());
        let base = |name: &str, default: &str| {
            get(name)
                .unwrap_or_else(|| default.to_owned())
                .trim_end_matches('/')
                .to_owned()
        };
        Some(GithubConfig {
            client_id: get("TOWN_GITHUB_CLIENT_ID")?,
            client_secret: get("TOWN_GITHUB_CLIENT_SECRET")?,
            oauth_base: base("TOWN_GITHUB_OAUTH_BASE", DEFAULT_GITHUB_OAUTH_BASE),
            api_base: base("TOWN_GITHUB_API_BASE", DEFAULT_GITHUB_API_BASE),
            callback_url: format!("{}/auth/github/callback", public_url.trim_end_matches('/')),
        })
    }
}

/// 秘钥不进 Debug 输出。
impl fmt::Debug for GithubConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GithubConfig")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("oauth_base", &self.oauth_base)
            .field("api_base", &self.api_base)
            .field("callback_url", &self.callback_url)
            .finish()
    }
}

/// 为玩家生成一次性登录令牌（64 位十六进制，15 分钟有效），明文只返回这一次。玩家不存在时返回 None。
pub async fn create_login_link(
    pool: &PgPool,
    player_id: i64,
) -> Result<Option<String>, sqlx::Error> {
    let token = random_token();
    let created: Option<i64> = sqlx::query_scalar(
        "INSERT INTO login_links (player_id, token_hash, expires_at)
         SELECT id, $2, now() + make_interval(mins => $3) FROM players WHERE id = $1
         RETURNING id",
    )
    .bind(player_id)
    .bind(digest(&token))
    .bind(LOGIN_LINK_MINUTES)
    .fetch_optional(pool)
    .await?;
    Ok(created.map(|_| token))
}

/// 兑换登录链接并签发会话。过期、已用、不存在一律 `LOGIN_LINK_INVALID`，不区分原因。
pub async fn redeem_login_link(pool: &PgPool, token: &str) -> ApiResult<(Player, Cookie<'static>)> {
    let mut tx = pool.begin().await?;
    let row: Option<(i64, String)> = sqlx::query_as(
        "WITH used AS (
             UPDATE login_links SET used_at = now()
             WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
             RETURNING player_id
         )
         SELECT p.id, p.nickname FROM used JOIN players p ON p.id = used.player_id",
    )
    .bind(digest(token))
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, nickname)) = row else {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "LOGIN_LINK_INVALID",
            "登录链接无效、已使用或已过期，请联系运营重新生成",
        ));
    };
    let cookie = auth::issue_session(&mut tx, id).await?;
    tx.commit().await?;
    Ok((Player { id, nickname }, cookie))
}

/// 在调用方事务里写入绑定。冲突时返回 409 `GITHUB_ALREADY_BOUND`（该账号已绑别的玩家）
/// 或 `PLAYER_ALREADY_BOUND`（该玩家已绑过），不写入任何数据，事务仍可继续使用。
pub async fn bind(
    conn: &mut PgConnection,
    player_id: i64,
    provider: &str,
    subject: &str,
    login: &str,
) -> ApiResult<()> {
    let inserted: Option<i64> = sqlx::query_scalar(
        "INSERT INTO external_identities (player_id, provider, subject, login)
         VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(player_id)
    .bind(provider)
    .bind(subject)
    .bind(login)
    .fetch_optional(&mut *conn)
    .await?;
    if inserted.is_some() {
        return Ok(());
    }
    let owner: Option<i64> = sqlx::query_scalar(
        "SELECT player_id FROM external_identities WHERE provider = $1 AND subject = $2",
    )
    .bind(provider)
    .bind(subject)
    .fetch_optional(&mut *conn)
    .await?;
    Err(match owner {
        Some(other) if other != player_id => ApiError::new(
            StatusCode::CONFLICT,
            "GITHUB_ALREADY_BOUND",
            "这个 GitHub 账号已经绑定了别的岛",
        ),
        _ => ApiError::new(
            StatusCode::CONFLICT,
            "PLAYER_ALREADY_BOUND",
            "你的岛已经绑定过 GitHub 账号",
        ),
    })
}

/// 按提供方账号找到绑定的玩家。
pub async fn find_player(
    pool: &PgPool,
    provider: &str,
    subject: &str,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT player_id FROM external_identities WHERE provider = $1 AND subject = $2",
    )
    .bind(provider)
    .bind(subject)
    .fetch_optional(pool)
    .await
}

/// 玩家绑定的 GitHub 用户名。
pub(crate) async fn github_login(
    pool: &PgPool,
    player_id: i64,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT login FROM external_identities WHERE player_id = $1 AND provider = $2",
    )
    .bind(player_id)
    .bind(GITHUB)
    .fetch_optional(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config(vars: &[(&str, &str)]) -> Option<GithubConfig> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        GithubConfig::from_lookup(|n| map.get(n).cloned(), "http://127.0.0.1:8080/")
    }

    #[test]
    fn github_disabled_without_id_or_secret() {
        assert!(config(&[]).is_none());
        assert!(config(&[("TOWN_GITHUB_CLIENT_ID", "id")]).is_none());
        assert!(config(&[("TOWN_GITHUB_CLIENT_SECRET", "s")]).is_none());
        assert!(
            config(&[
                ("TOWN_GITHUB_CLIENT_ID", "id"),
                ("TOWN_GITHUB_CLIENT_SECRET", " ")
            ])
            .is_none()
        );
    }

    #[test]
    fn github_config_defaults_and_callback() {
        let c = config(&[
            ("TOWN_GITHUB_CLIENT_ID", "id"),
            ("TOWN_GITHUB_CLIENT_SECRET", "s3cr3t"),
        ])
        .unwrap();
        assert_eq!(c.oauth_base, "https://github.com");
        assert_eq!(c.api_base, "https://api.github.com");
        assert_eq!(c.callback_url, "http://127.0.0.1:8080/auth/github/callback");

        let c = config(&[
            ("TOWN_GITHUB_CLIENT_ID", "id"),
            ("TOWN_GITHUB_CLIENT_SECRET", "s3cr3t"),
            ("TOWN_GITHUB_OAUTH_BASE", "http://127.0.0.1:9000/"),
            ("TOWN_GITHUB_API_BASE", "http://127.0.0.1:9001"),
        ])
        .unwrap();
        assert_eq!(c.oauth_base, "http://127.0.0.1:9000");
        assert_eq!(c.api_base, "http://127.0.0.1:9001");
    }

    #[test]
    fn github_secret_is_redacted_in_debug() {
        let c = config(&[
            ("TOWN_GITHUB_CLIENT_ID", "id"),
            ("TOWN_GITHUB_CLIENT_SECRET", "s3cr3t"),
        ])
        .unwrap();
        let shown = format!("{c:?} {c:#?}");
        assert!(!shown.contains("s3cr3t"), "{shown}");
        assert!(shown.contains("<redacted>"));
    }
}
