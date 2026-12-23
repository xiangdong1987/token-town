//! 运营账号、登录（密码 + TOTP，或 GitHub + TOTP）与后台会话。和玩家账号、玩家会话、AI 令牌完全分开：
//! 后台只认 `town_admin` 这个 Cookie，从不读玩家会话或 Authorization 头。

use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use sqlx::PgPool;

use super::totp;
use crate::AppState;
use crate::auth::{digest, random_token};
use crate::error::{ApiError, ApiResult};

pub const ADMIN_COOKIE: &str = "town_admin";
const COOKIE_PATH: &str = "/admin";
const SESSION_HOURS: i64 = 12;
/// 连续失败这么多次后锁定。
const MAX_FAILED_LOGINS: i32 = 5;
const LOCK_MINUTES: i32 = 15;
/// GitHub 回调后签发的登录票：只能用一次，5 分钟内凭验证码换成后台会话。
pub const TICKET_COOKIE: &str = "town_admin_ticket";
const TICKET_SECS: i64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// 只读：看板与查询。
    Viewer,
    /// 处置：另外可冻结、解冻、调整余额。
    Operator,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "viewer" => Some(Role::Viewer),
            "operator" => Some(Role::Operator),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Operator => "operator",
        }
    }
}

/// 已登录的运营。
pub struct Admin {
    pub id: i64,
    pub username: String,
    pub role: Role,
}

/// 只接受处置角色的运营。
pub struct Operator(pub Admin);

fn unauthorized() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "ADMIN_UNAUTHORIZED",
        "请先登录运营后台",
    )
}

impl FromRequestParts<AppState> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar.get(ADMIN_COOKIE).ok_or_else(unauthorized)?;
        let row: Option<(i64, String, String)> = sqlx::query_as(
            "SELECT u.id, u.username, u.role FROM admin_sessions s
             JOIN admin_users u ON u.id = s.admin_id
             WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now()
               AND u.disabled_at IS NULL",
        )
        .bind(digest(token.value()))
        .fetch_optional(&state.pool)
        .await?;
        let (id, username, role) = row.ok_or_else(unauthorized)?;
        let role = Role::parse(&role).ok_or_else(unauthorized)?;
        Ok(Admin { id, username, role })
    }
}

impl FromRequestParts<AppState> for Operator {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let admin = Admin::from_request_parts(parts, state).await?;
        if admin.role != Role::Operator {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "ADMIN_FORBIDDEN",
                "只读账号不能执行处置",
            ));
        }
        Ok(Operator(admin))
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn login_failed() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "ADMIN_LOGIN_FAILED",
        "用户名、密码或验证码不正确",
    )
}

/// 密码 + TOTP 登录。连续失败 5 次锁定 15 分钟；同一个验证码不能用两次。
pub async fn login(
    pool: &PgPool,
    username: &str,
    password: &str,
    code: &str,
) -> ApiResult<(Admin, Cookie<'static>)> {
    login_at(pool, username, password, code, unix_now()).await
}

pub(crate) async fn login_at(
    pool: &PgPool,
    username: &str,
    password: &str,
    code: &str,
    now: u64,
) -> ApiResult<(Admin, Cookie<'static>)> {
    let mut tx = pool.begin().await?;
    type Row = (i64, String, Vec<u8>, Vec<u8>, Option<i64>, bool, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, role, password_hash, totp_secret, totp_last_step,
                COALESCE(locked_until > now(), false), disabled_at IS NOT NULL
         FROM admin_users WHERE username = $1 FOR UPDATE",
    )
    .bind(username.trim())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, role, password_hash, secret, last_step, is_locked, disabled)) = row else {
        return Err(login_failed());
    };
    if disabled {
        return Err(login_failed());
    }
    if is_locked {
        return Err(locked());
    }
    let step = (digest(password) == password_hash)
        .then(|| totp::verify(&secret, code, now, last_step.map(|s| s as u64)))
        .flatten();
    finish_login(tx, id, username.trim().to_owned(), &role, step).await
}

/// 第二因素校验完之后的共同一段：`step` 为 None 记一次失败（满 5 次锁 15 分钟）并报错；
/// 否则清零失败次数、记下这个时间步（同一验证码不能再用）并签发 12 小时会话。
async fn finish_login(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    id: i64,
    username: String,
    role: &str,
    step: Option<u64>,
) -> ApiResult<(Admin, Cookie<'static>)> {
    let Some(step) = step else {
        sqlx::query(
            "UPDATE admin_users SET
                 failed_logins = CASE WHEN failed_logins + 1 >= $2 THEN 0 ELSE failed_logins + 1 END,
                 locked_until = CASE WHEN failed_logins + 1 >= $2
                                     THEN now() + make_interval(mins => $3) ELSE locked_until END
             WHERE id = $1",
        )
        .bind(id)
        .bind(MAX_FAILED_LOGINS)
        .bind(LOCK_MINUTES)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Err(login_failed());
    };
    sqlx::query(
        "UPDATE admin_users SET failed_logins = 0, locked_until = NULL, totp_last_step = $2 WHERE id = $1",
    )
    .bind(id)
    .bind(step as i64)
    .execute(&mut *tx)
    .await?;
    let token = random_token();
    sqlx::query(
        "INSERT INTO admin_sessions (admin_id, token_hash, expires_at)
         VALUES ($1, $2, now() + make_interval(hours => $3))",
    )
    .bind(id)
    .bind(digest(&token))
    .bind(SESSION_HOURS as i32)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let role = Role::parse(role).ok_or_else(login_failed)?;
    Ok((Admin { id, username, role }, session_cookie(token)))
}

fn locked() -> ApiError {
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "ADMIN_LOCKED",
        "失败次数过多，账号暂时锁定，请 15 分钟后再试",
    )
}

fn ticket_invalid() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "ADMIN_GITHUB_TICKET_INVALID",
        "GitHub 登录已过期，请重新点「用 GitHub 登录」",
    )
}

/// GitHub 回调用：给绑定了这个 GitHub 数字 ID、且未停用的运营账号签发登录票，顺带刷新展示用的
/// GitHub 用户名。没有这样的账号时返回 None。
pub async fn issue_ticket(
    pool: &PgPool,
    github_id: i64,
    login: &str,
) -> sqlx::Result<Option<Cookie<'static>>> {
    let mut tx = pool.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(
        "UPDATE admin_users SET github_login = $2
         WHERE github_id = $1 AND disabled_at IS NULL RETURNING id",
    )
    .bind(github_id)
    .bind(login)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return Ok(None);
    };
    let token = random_token();
    sqlx::query(
        "INSERT INTO admin_login_tickets (admin_id, github_id, token_hash, expires_at)
         VALUES ($1, $2, $3, now() + make_interval(secs => $4))",
    )
    .bind(id)
    .bind(github_id)
    .bind(digest(&token))
    .bind(TICKET_SECS as f64)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(ticket_cookie(token, TICKET_SECS)))
}

fn ticket_cookie(value: String, max_age_secs: i64) -> Cookie<'static> {
    Cookie::build((TICKET_COOKIE, value))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Strict)
        .path(COOKIE_PATH)
        .max_age(time::Duration::seconds(max_age_secs))
        .build()
}

/// 删除登录票 cookie 的 Set-Cookie。
pub fn clear_ticket() -> Cookie<'static> {
    ticket_cookie(String::new(), 0)
}

/// 凭 GitHub 登录票加验证码登录。失败次数、锁定与「同一验证码不能用两次」都和密码登录共用；
/// 成功后票据作废。票据缺失、伪造、过期、用过或账号已停用一律 `ADMIN_GITHUB_TICKET_INVALID`。
pub async fn login_github(
    pool: &PgPool,
    jar: &CookieJar,
    code: &str,
) -> ApiResult<(Admin, Cookie<'static>)> {
    login_github_at(pool, jar, code, unix_now()).await
}

pub(crate) async fn login_github_at(
    pool: &PgPool,
    jar: &CookieJar,
    code: &str,
    now: u64,
) -> ApiResult<(Admin, Cookie<'static>)> {
    let token = jar.get(TICKET_COOKIE).ok_or_else(ticket_invalid)?;
    let mut tx = pool.begin().await?;
    type Row = (i64, i64, String, String, Vec<u8>, Option<i64>, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT t.id, u.id, u.username, u.role, u.totp_secret, u.totp_last_step,
                COALESCE(u.locked_until > now(), false)
         FROM admin_login_tickets t JOIN admin_users u ON u.id = t.admin_id
         WHERE t.token_hash = $1 AND t.used_at IS NULL AND t.expires_at > now()
           AND u.disabled_at IS NULL AND u.github_id = t.github_id
         FOR UPDATE OF t, u",
    )
    .bind(digest(token.value()))
    .fetch_optional(&mut *tx)
    .await?;
    let (ticket_id, id, username, role, secret, last_step, is_locked) =
        row.ok_or_else(ticket_invalid)?;
    if is_locked {
        return Err(locked());
    }
    let step = totp::verify(&secret, code, now, last_step.map(|s| s as u64));
    if step.is_some() {
        sqlx::query("UPDATE admin_login_tickets SET used_at = now() WHERE id = $1")
            .bind(ticket_id)
            .execute(&mut *tx)
            .await?;
    }
    finish_login(tx, id, username, &role, step).await
}

fn session_cookie(token: String) -> Cookie<'static> {
    Cookie::build((ADMIN_COOKIE, token))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Strict)
        .path(COOKIE_PATH)
        .max_age(time::Duration::hours(SESSION_HOURS))
        .build()
}

pub async fn logout(pool: &PgPool, jar: CookieJar) -> ApiResult<CookieJar> {
    if let Some(token) = jar.get(ADMIN_COOKIE) {
        sqlx::query("UPDATE admin_sessions SET revoked_at = now() WHERE token_hash = $1")
            .bind(digest(token.value()))
            .execute(pool)
            .await?;
    }
    Ok(jar.remove(Cookie::build(ADMIN_COOKIE).path(COOKIE_PATH)))
}

/// 新建或重置运营账号后只出现一次的凭据。
pub struct Credentials {
    pub username: String,
    pub password: String,
    /// TOTP 密钥原文；命令行展示 Base32 与 otpauth 链接，测试用它算验证码。
    pub totp_secret: Vec<u8>,
}

impl Credentials {
    pub fn otpauth_uri(&self) -> String {
        totp::otpauth_uri(&self.username, &self.totp_secret)
    }

    pub fn totp_base32(&self) -> String {
        totp::base32(&self.totp_secret)
    }

    /// 某一时刻的验证码（测试与排障用）。
    pub fn code_at(&self, unix_seconds: u64) -> String {
        totp::code_at(&self.totp_secret, unix_seconds)
    }
}

fn new_secrets() -> (String, Vec<u8>) {
    let mut secret = vec![0u8; 20];
    getrandom::fill(&mut secret).expect("系统随机数不可用");
    (random_token(), secret)
}

#[derive(Debug)]
pub enum AccountError {
    InvalidUsername,
    Exists,
    NotFound,
    GithubTaken,
    Db(sqlx::Error),
}

impl std::fmt::Display for AccountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AccountError::InvalidUsername => {
                write!(f, "用户名只能用 2–32 位小写字母、数字和 _ . -")
            }
            AccountError::Exists => write!(f, "用户名已存在"),
            AccountError::NotFound => write!(f, "找不到这个运营账号"),
            AccountError::GithubTaken => write!(f, "这个 GitHub 账号已绑定其他运营账号"),
            AccountError::Db(e) => write!(f, "数据库错误：{e}"),
        }
    }
}

impl std::error::Error for AccountError {}

impl From<sqlx::Error> for AccountError {
    fn from(e: sqlx::Error) -> Self {
        AccountError::Db(e)
    }
}

fn valid_username(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
}

/// 新建运营账号（命令行 `town-server admin create`）。返回只出现一次的密码和 TOTP 密钥。
pub async fn create_admin(
    pool: &PgPool,
    username: &str,
    role: Role,
) -> Result<Credentials, AccountError> {
    if !valid_username(username) {
        return Err(AccountError::InvalidUsername);
    }
    let (password, secret) = new_secrets();
    let inserted: Option<i64> = sqlx::query_scalar(
        "INSERT INTO admin_users (username, role, password_hash, totp_secret) VALUES ($1, $2, $3, $4)
         ON CONFLICT (username) DO NOTHING RETURNING id",
    )
    .bind(username)
    .bind(role.as_str())
    .bind(digest(&password))
    .bind(&secret)
    .fetch_optional(pool)
    .await?;
    inserted.ok_or(AccountError::Exists)?;
    Ok(Credentials {
        username: username.to_owned(),
        password,
        totp_secret: secret,
    })
}

/// 重置密码与 TOTP，解除锁定并重新启用，撤销该账号所有会话（换手机或密码泄露时用）。
pub async fn reset_admin(pool: &PgPool, username: &str) -> Result<Credentials, AccountError> {
    let (password, secret) = new_secrets();
    let mut tx = pool.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(
        "UPDATE admin_users SET password_hash = $2, totp_secret = $3, totp_last_step = NULL,
                failed_logins = 0, locked_until = NULL, disabled_at = NULL
         WHERE username = $1 RETURNING id",
    )
    .bind(username)
    .bind(digest(&password))
    .bind(&secret)
    .fetch_optional(&mut *tx)
    .await?;
    let id = id.ok_or(AccountError::NotFound)?;
    revoke_sessions(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Credentials {
        username: username.to_owned(),
        password,
        totp_secret: secret,
    })
}

/// 停用运营账号并撤销其所有会话。处置记录保留。
pub async fn disable_admin(pool: &PgPool, username: &str) -> Result<(), AccountError> {
    let mut tx = pool.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(
        "UPDATE admin_users SET disabled_at = COALESCE(disabled_at, now()) WHERE username = $1 RETURNING id",
    )
    .bind(username)
    .fetch_optional(&mut *tx)
    .await?;
    let id = id.ok_or(AccountError::NotFound)?;
    revoke_sessions(&mut tx, id).await?;
    tx.commit().await?;
    Ok(())
}

/// 把运营账号绑到一个 GitHub 数字 ID（命令行 `admin link-github`）。`login` 只用于展示。
/// 同一个 GitHub 只能绑一个运营账号；重复绑到同一个账号算成功。
pub async fn link_github(
    pool: &PgPool,
    username: &str,
    github_id: i64,
    login: &str,
) -> Result<(), AccountError> {
    let mut tx = pool.begin().await?;
    let owner: Option<String> =
        sqlx::query_scalar("SELECT username FROM admin_users WHERE github_id = $1")
            .bind(github_id)
            .fetch_optional(&mut *tx)
            .await?;
    if owner.as_deref().is_some_and(|o| o != username) {
        return Err(AccountError::GithubTaken);
    }
    let updated =
        sqlx::query("UPDATE admin_users SET github_id = $2, github_login = $3 WHERE username = $1")
            .bind(username)
            .bind(github_id)
            .bind(login)
            .execute(&mut *tx)
            .await
            .map_err(|e| match &e {
                sqlx::Error::Database(d) if d.is_unique_violation() => AccountError::GithubTaken,
                _ => AccountError::Db(e),
            })?;
    if updated.rows_affected() == 0 {
        return Err(AccountError::NotFound);
    }
    tx.commit().await?;
    Ok(())
}

/// 解除运营账号的 GitHub 绑定；之后只能用密码加验证码登录。
pub async fn unlink_github(pool: &PgPool, username: &str) -> Result<(), AccountError> {
    let updated = sqlx::query(
        "UPDATE admin_users SET github_id = NULL, github_login = NULL WHERE username = $1",
    )
    .bind(username)
    .execute(pool)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(AccountError::NotFound);
    }
    Ok(())
}

/// 撤销该账号所有会话，并作废还没用掉的 GitHub 登录票（reset、disable 时调用）。
async fn revoke_sessions(conn: &mut sqlx::PgConnection, admin_id: i64) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE admin_sessions SET revoked_at = now() WHERE admin_id = $1 AND revoked_at IS NULL",
    )
    .bind(admin_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE admin_login_tickets SET used_at = now() WHERE admin_id = $1 AND used_at IS NULL",
    )
    .bind(admin_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_cookie_is_scoped_and_strict() {
        let c = session_cookie("t".into());
        assert_eq!(c.name(), ADMIN_COOKIE);
        assert_eq!(c.path(), Some("/admin"));
        assert_eq!(c.http_only(), Some(true));
        assert_eq!(c.secure(), Some(true));
        assert_eq!(c.same_site(), Some(SameSite::Strict));
    }

    #[test]
    fn ticket_cookie_is_scoped_strict_and_short() {
        let c = ticket_cookie("t".into(), TICKET_SECS);
        assert_eq!(c.name(), TICKET_COOKIE);
        assert_eq!(c.path(), Some("/admin"));
        assert_eq!(c.http_only(), Some(true));
        assert_eq!(c.secure(), Some(true));
        assert_eq!(c.same_site(), Some(SameSite::Strict));
        assert_eq!(c.max_age(), Some(time::Duration::seconds(300)));
        assert_eq!(clear_ticket().max_age(), Some(time::Duration::ZERO));
    }

    #[test]
    fn usernames() {
        assert!(valid_username("ops"));
        assert!(valid_username("li.lei-2"));
        assert!(!valid_username("a"));
        assert!(!valid_username("Admin"));
        assert!(!valid_username("运营"));
        assert!(!valid_username("a b"));
    }
}
