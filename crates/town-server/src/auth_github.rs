//! GitHub OAuth 网页流程：`/auth/github/start` 发起（302 到 GitHub 授权页），
//! `/auth/github/callback` 回调（换令牌、读用户，再按意图登录 / 绑定 / 入驻 / 开放注册，或给运营签发后台登录票）。
//!
//! - state 随机 32 字节，只把摘要和意图放进短期 cookie `town_oauth`（10 分钟、HttpOnly、
//!   SameSite=Lax、Path=/auth/github）；回调里无论成败都删除这个 cookie，并在库里记下用过的
//!   摘要，同一个 state 只能回调一次。
//! - `bind` 的 cookie 记录发起者，回调时会话玩家必须是同一人。
//! - 不申请任何 scope。GitHub 访问令牌只在内存里用一次，授权码、令牌、客户端秘钥都不进日志。
//! - 跳转只去本站固定路径，结果放在 `auth=<结果码>` 里给网页显示。

use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::accounts::{self, GITHUB, GithubConfig};
use crate::auth::{self, digest, random_token};
use crate::commands;
use crate::error::{ApiError, ApiResult};

const STATE_COOKIE: &str = "town_oauth";
const STATE_PATH: &str = "/auth/github";
const STATE_TTL_SECS: i64 = 600;
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
/// GitHub 入驻时在同一事务里执行 settle 用的幂等键（新玩家的第一条命令）。
const JOIN_SETTLE_KEY: &str = "github-join";
const COOKIE_VERSION: &str = "v1";
/// 登录后回跳地址的最大长度（字节）；cookie 里按十六进制存，所以体积有上限。
const RETURN_TO_MAX: usize = 1024;

/// 登录后可以回跳的站内路径：只有授权同意页，不含 `//`、`\`、空白与控制字符。
fn valid_return_to(p: &str) -> bool {
    p.len() <= RETURN_TO_MAX
        && p.starts_with("/oauth/authorize?")
        && !p.contains("//")
        && !p.contains('\\')
        && p.bytes().all(|b| b.is_ascii_graphic())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Intent {
    Login,
    Bind,
    Join,
    /// 开放注册：不要邀请码，受 GitHub 账号年龄与每日名额限制（见 [`crate::OpenSignup`]）。
    Signup,
    /// 运营后台：只签发一张登录票，还要验证码才能换成后台会话（见 `admin::auth`）。
    Admin,
}

impl Intent {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "login" => Some(Intent::Login),
            "bind" => Some(Intent::Bind),
            "join" => Some(Intent::Join),
            "signup" => Some(Intent::Signup),
            "admin" => Some(Intent::Admin),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Intent::Login => "login",
            Intent::Bind => "bind",
            Intent::Join => "join",
            Intent::Signup => "signup",
            Intent::Admin => "admin",
        }
    }
}

/// state cookie 的内容。只存 state 的摘要；不实现 Debug，免得邀请码进日志。
struct Pending {
    state_hash: Vec<u8>,
    intent: Intent,
    /// Unix 秒。
    expires_at: i64,
    /// `bind` 的发起者。
    player_id: Option<i64>,
    /// `join` 的邀请码与昵称。
    code: Option<String>,
    nickname: Option<String>,
    /// `login` 成功后回跳的站内路径（见 [`valid_return_to`]）。
    return_to: Option<String>,
}

impl Pending {
    /// `v1.<摘要>.<意图>.<到期秒>.<玩家>.<邀请码 hex>.<昵称 hex>[.<回跳路径 hex>]`，cookie 值里只有 `[0-9a-z.]`。
    /// 没有回跳路径时省略最后一段，与旧格式一致。
    fn encode(&self) -> String {
        let text = |v: &Option<String>| v.as_deref().map(hex::encode).unwrap_or_default();
        let mut out = format!(
            "{COOKIE_VERSION}.{}.{}.{}.{}.{}.{}",
            hex::encode(&self.state_hash),
            self.intent.as_str(),
            self.expires_at,
            self.player_id.map(|p| p.to_string()).unwrap_or_default(),
            text(&self.code),
            text(&self.nickname),
        );
        if self.return_to.is_some() {
            out.push('.');
            out.push_str(&text(&self.return_to));
        }
        out
    }

    fn decode(raw: &str) -> Option<Self> {
        let parts: Vec<&str> = raw.split('.').collect();
        let (version, hash, intent, exp, player, code, nickname, return_to) = match parts.as_slice()
        {
            [a, b, c, d, e, f, g] => (a, b, c, d, e, f, g, &""),
            [a, b, c, d, e, f, g, h] => (a, b, c, d, e, f, g, h),
            _ => return None,
        };
        if *version != COOKIE_VERSION {
            return None;
        }
        let state_hash = hex::decode(hash).ok().filter(|h| h.len() == 32)?;
        let intent = Intent::parse(intent)?;
        let expires_at = exp.parse().ok()?;
        let player_id = match *player {
            "" => None,
            p => Some(p.parse().ok()?),
        };
        let text = |v: &str| -> Option<Option<String>> {
            if v.is_empty() {
                return Some(None);
            }
            Some(Some(String::from_utf8(hex::decode(v).ok()?).ok()?))
        };
        let pending = Pending {
            state_hash,
            intent,
            expires_at,
            player_id,
            code: text(code)?,
            nickname: text(nickname)?,
            return_to: text(return_to)?,
        };
        let return_ok = match &pending.return_to {
            None => true,
            Some(r) => intent == Intent::Login && valid_return_to(r),
        };
        let consistent = return_ok
            && match intent {
                Intent::Login => pending.player_id.is_none() && pending.code.is_none(),
                Intent::Bind => pending.player_id.is_some() && pending.code.is_none(),
                Intent::Join => pending.player_id.is_none() && pending.code.is_some(),
                Intent::Signup => {
                    pending.player_id.is_none()
                        && pending.code.is_none()
                        && pending.nickname.is_some()
                }
                Intent::Admin => pending.player_id.is_none() && pending.code.is_none(),
            };
        consistent.then_some(pending)
    }

    /// 回调带回的 state 与 cookie 一致且未过期。cookie 没有签名，到期时间可被伪造：
    /// 超过「现在 + 10 分钟」的一律拒绝，不让伪造的远期记录进库。
    fn accepts(&self, state: &str, now: i64) -> bool {
        now <= self.expires_at
            && self.expires_at <= now.saturating_add(STATE_TTL_SECS)
            && digest(state) == self.state_hash
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

fn found(location: &str) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, location.to_owned())]).into_response()
}

/// 在本站路径上加 `auth=<结果码>`。
fn with_auth(path: &str, result: &str) -> String {
    let sep = if path.contains('?') { '&' } else { '?' };
    format!("{path}{sep}auth={result}")
}

/// 入驻页地址。邀请码只在是纯字母数字时带上，防止拼进别的参数。
fn join_path(code: &str) -> String {
    if !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()) {
        format!("/join?code={code}")
    } else {
        "/".to_owned()
    }
}

async fn island_path(state: &AppState, player_id: i64) -> Result<String, sqlx::Error> {
    let island: Option<i64> =
        sqlx::query_scalar("SELECT id FROM islands WHERE world_id = $1 AND owner_id = $2")
            .bind(state.world_id)
            .bind(player_id)
            .fetch_optional(&state.pool)
            .await?;
    Ok(island.map_or_else(|| "/".to_owned(), |id| format!("/island/{id}")))
}

/// 会话里的玩家；未登录为 None。
async fn session_player(state: &AppState, jar: &CookieJar) -> ApiResult<Option<i64>> {
    match auth::current(state, jar).await {
        Ok(p) => Ok(Some(p.id)),
        Err(e) if e.code == "UNAUTHORIZED" => Ok(None),
        Err(e) => Err(e),
    }
}

/// 业务错误（4xx）变成带结果码的跳转；服务器错误照常返回。
fn redirect_on_client_error(e: ApiError, home: &str) -> ApiResult<String> {
    if e.status.is_client_error() {
        Ok(with_auth(home, e.code))
    } else {
        Err(e)
    }
}

#[derive(Deserialize)]
pub struct StartQuery {
    intent: Option<String>,
    code: Option<String>,
    nickname: Option<String>,
    return_to: Option<String>,
}

/// `GET /auth/github/start?intent=login|bind|join|signup|admin[&code&nickname][&return_to]`。未启用 GitHub 时 404。
pub async fn start(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<StartQuery>,
) -> Response {
    let Some(cfg) = state.github.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match begin(&state, &cfg, &jar, q).await {
        Ok(Begin::Github { location, cookie }) => {
            (jar.add(cookie), found(&location)).into_response()
        }
        Ok(Begin::Back(location)) => found(&location),
        Err(e) => e.into_response(),
    }
}

enum Begin {
    /// 去 GitHub 授权，带上 state cookie。
    Github {
        location: String,
        cookie: Cookie<'static>,
    },
    /// 发起前就能判定失败，直接回网页。
    Back(String),
}

async fn begin(
    state: &AppState,
    cfg: &GithubConfig,
    jar: &CookieJar,
    q: StartQuery,
) -> ApiResult<Begin> {
    let intent =
        q.intent.as_deref().and_then(Intent::parse).ok_or_else(|| {
            ApiError::bad_request("intent 只能是 login、bind、join、signup 或 admin")
        })?;
    let mut pending = Pending {
        state_hash: Vec::new(),
        intent,
        expires_at: unix_now() + STATE_TTL_SECS,
        player_id: None,
        code: None,
        nickname: None,
        return_to: None,
    };
    match intent {
        // 不合法的回跳路径直接忽略，登录后照旧去自己的岛。
        Intent::Login => pending.return_to = q.return_to.filter(|r| valid_return_to(r)),
        Intent::Bind => match session_player(state, jar).await? {
            Some(id) => pending.player_id = Some(id),
            None => return Ok(Begin::Back(with_auth("/", "UNAUTHORIZED"))),
        },
        Intent::Join => {
            let code = q.code.unwrap_or_default();
            let home = join_path(&code);
            if code.is_empty() {
                return Ok(Begin::Back(with_auth(&home, "INVITE_INVALID")));
            }
            let nickname = match auth::clean_nickname(q.nickname.as_deref().unwrap_or_default()) {
                Ok(n) => n,
                Err(e) => return redirect_on_client_error(e, &home).map(Begin::Back),
            };
            if let Err(e) = auth::check_invite(&state.pool, state.world_id, &code).await {
                return redirect_on_client_error(e, &home).map(Begin::Back);
            }
            pending.code = Some(code);
            pending.nickname = Some(nickname);
        }
        Intent::Signup => {
            if state.open_signup.is_none() {
                return Ok(Begin::Back(with_auth("/", "SIGNUP_CLOSED")));
            }
            let nickname = match auth::clean_nickname(q.nickname.as_deref().unwrap_or_default()) {
                Ok(n) => n,
                Err(e) => return redirect_on_client_error(e, "/").map(Begin::Back),
            };
            pending.nickname = Some(nickname);
        }
        Intent::Admin => {}
    }
    let secret = random_token();
    pending.state_hash = digest(&secret);
    let location = reqwest::Url::parse_with_params(
        &format!("{}/login/oauth/authorize", cfg.oauth_base),
        [
            ("client_id", cfg.client_id.as_str()),
            ("redirect_uri", cfg.callback_url.as_str()),
            ("state", secret.as_str()),
        ],
    )
    .map_err(|_| {
        eprintln!("TOWN_GITHUB_OAUTH_BASE 不是合法地址");
        internal()
    })?
    .to_string();
    let cookie = Cookie::build((STATE_COOKIE, pending.encode()))
        .http_only(true)
        .same_site(SameSite::Lax)
        .path(STATE_PATH)
        .max_age(time::Duration::seconds(STATE_TTL_SECS))
        .build();
    Ok(Begin::Github { location, cookie })
}

fn internal() -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNAL",
        "服务暂时不可用",
    )
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
}

/// `GET /auth/github/callback?code&state`。未启用 GitHub 时 404。
pub async fn callback(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let Some(cfg) = state.github.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let pending = jar
        .get(STATE_COOKIE)
        .and_then(|c| Pending::decode(c.value()));
    let outcome = finish(&state, &cfg, &jar, pending, q).await;
    // 无论成败都删除 state cookie（浏览器没带也照样下发删除）。
    let jar = jar.add(
        Cookie::build((STATE_COOKIE, ""))
            .http_only(true)
            .same_site(SameSite::Lax)
            .path(STATE_PATH)
            .max_age(time::Duration::ZERO)
            .build(),
    );
    match outcome {
        Ok((Some(session), location)) => (jar.add(session), found(&location)).into_response(),
        Ok((None, location)) => (jar, found(&location)).into_response(),
        Err(e) => (jar, e).into_response(),
    }
}

/// 回调结果：（新会话 cookie, 跳转地址）。
type Outcome = (Option<Cookie<'static>>, String);

async fn finish(
    state: &AppState,
    cfg: &GithubConfig,
    jar: &CookieJar,
    pending: Option<Pending>,
    q: CallbackQuery,
) -> ApiResult<Outcome> {
    let Some(pending) = pending else {
        return Ok((None, with_auth("/", "AUTH_STATE_INVALID")));
    };
    // 只有 bind 需要会话。
    let session = match pending.intent {
        Intent::Bind => session_player(state, jar).await?,
        _ => None,
    };
    let home = match pending.intent {
        Intent::Login => "/".to_owned(),
        Intent::Bind => match session {
            Some(id) => island_path(state, id).await?,
            None => "/".to_owned(),
        },
        Intent::Join => join_path(pending.code.as_deref().unwrap_or_default()),
        Intent::Signup => "/".to_owned(),
        Intent::Admin => ADMIN_HOME.to_owned(),
    };
    let back = |result: &str| Ok((None, with_auth(&home, result)));

    let state_ok = q
        .state
        .as_deref()
        .is_some_and(|s| pending.accepts(s, unix_now()));
    // bind：回调时的会话必须是发起绑定的那位玩家。
    let same_player = pending.intent != Intent::Bind || pending.player_id == session;
    if !state_ok || !same_player || !consume_state(state, &pending).await? {
        return back("AUTH_STATE_INVALID");
    }
    // 玩家在 GitHub 上拒绝授权时没有 code。
    let Some(code) = q.code.filter(|c| !c.is_empty()) else {
        return back("GITHUB_FAILED");
    };
    let Ok(user) = fetch_user(cfg, &code).await else {
        return back("GITHUB_FAILED");
    };
    match pending.intent {
        Intent::Login => login(state, &user, pending.return_to.as_deref()).await,
        Intent::Bind => {
            let player_id = pending.player_id.unwrap_or_default();
            Ok((None, bind(state, player_id, &user, &home).await?))
        }
        Intent::Join => join(state, &pending, &user, &home).await,
        Intent::Signup => signup(state, &pending, &user).await,
        Intent::Admin => admin_ticket(state, &user).await,
    }
}

/// 运营后台的登录页。
const ADMIN_HOME: &str = "/admin/";

/// 运营：按 GitHub 数字 ID 找到未停用的运营账号，签发登录票并让后台页面要验证码；
/// 没绑定或已停用的一律只回 `ADMIN_GITHUB_NOT_LINKED`，不签发任何东西。
async fn admin_ticket(state: &AppState, user: &GithubUser) -> ApiResult<Outcome> {
    let id = i64::try_from(user.id).unwrap_or(-1);
    match crate::admin::auth::issue_ticket(&state.pool, id, &user.login).await? {
        Some(ticket) => Ok((Some(ticket), with_auth(ADMIN_HOME, "github_totp"))),
        None => Ok((None, with_auth(ADMIN_HOME, "ADMIN_GITHUB_NOT_LINKED"))),
    }
}

/// 记下用过的 state 摘要；已经用过返回 false。顺带清理过期记录。
async fn consume_state(state: &AppState, pending: &Pending) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM oauth_states_used WHERE expires_at < now()")
        .execute(&state.pool)
        .await?;
    let fresh: Option<i32> = sqlx::query_scalar(
        "INSERT INTO oauth_states_used (state_hash, expires_at)
         VALUES ($1, LEAST(to_timestamp($2), now() + make_interval(secs => $3)))
         ON CONFLICT DO NOTHING RETURNING 1",
    )
    .bind(&pending.state_hash)
    .bind(pending.expires_at as f64)
    .bind(STATE_TTL_SECS as f64)
    .fetch_optional(&state.pool)
    .await?;
    Ok(fresh.is_some())
}

/// 刷新展示用的 GitHub 用户名。
async fn refresh_login(state: &AppState, user: &GithubUser) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE external_identities SET login = $3 WHERE provider = $1 AND subject = $2")
        .bind(GITHUB)
        .bind(user.subject())
        .bind(&user.login)
        .execute(&state.pool)
        .await?;
    Ok(())
}

async fn login(state: &AppState, user: &GithubUser, return_to: Option<&str>) -> ApiResult<Outcome> {
    let Some(player_id) = accounts::find_player(&state.pool, GITHUB, &user.subject()).await? else {
        return Ok((None, with_auth("/", "github_not_bound")));
    };
    refresh_login(state, user).await?;
    let mut tx = state.pool.begin().await?;
    let cookie = auth::issue_session(&mut tx, player_id).await?;
    tx.commit().await?;
    if let Some(back) = return_to {
        return Ok((Some(cookie), back.to_owned()));
    }
    let target = island_path(state, player_id).await?;
    Ok((Some(cookie), with_auth(&target, "github_login_ok")))
}

async fn bind(
    state: &AppState,
    player_id: i64,
    user: &GithubUser,
    home: &str,
) -> ApiResult<String> {
    // 同一个 GitHub 再绑同一位玩家算成功。
    if accounts::find_player(&state.pool, GITHUB, &user.subject()).await? == Some(player_id) {
        refresh_login(state, user).await?;
        return Ok(with_auth(home, "github_bind_ok"));
    }
    let mut tx = state.pool.begin().await?;
    if let Err(e) = accounts::bind(&mut tx, player_id, GITHUB, &user.subject(), &user.login).await {
        return redirect_on_client_error(e, home);
    }
    tx.commit().await?;
    Ok(with_auth(home, "github_bind_ok"))
}

/// 一个事务里：兑换邀请码、建玩家、写绑定、入驻建岛、签发会话。任一步失败整体回滚，邀请码不被消耗。
async fn join(
    state: &AppState,
    pending: &Pending,
    user: &GithubUser,
    home: &str,
) -> ApiResult<Outcome> {
    let back = |r: ApiResult<String>| r.map(|location| (None, location));
    let code = pending.code.as_deref().unwrap_or_default();
    let nickname = match auth::clean_nickname(pending.nickname.as_deref().unwrap_or_default()) {
        Ok(n) => n,
        Err(e) => return back(redirect_on_client_error(e, home)),
    };
    let mut tx = state.pool.begin().await?;
    let player = match auth::redeem_in(&mut tx, state.world_id, code, nickname).await {
        Ok(p) => p,
        Err(e) => return back(redirect_on_client_error(e, home)),
    };
    if let Err(e) = accounts::bind(&mut tx, player.id, GITHUB, &user.subject(), &user.login).await {
        return back(redirect_on_client_error(e, home));
    }
    settle_and_sign_in(tx, state, &player).await
}

/// 入驻的后半段（邀请码入驻与开放注册共用）：settle 建岛、签发会话、提交事务，跳到自己的岛。
async fn settle_and_sign_in(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    state: &AppState,
    player: &auth::Player,
) -> ApiResult<Outcome> {
    let (settled, changed) = commands::run(
        &mut tx,
        state,
        player,
        JOIN_SETTLE_KEY,
        json!({ "type": "settle" }),
    )
    .await?;
    let cookie = auth::issue_session(&mut tx, player.id).await?;
    tx.commit().await?;
    commands::notify_islands(state, &changed);
    let target = match settled["islandId"].as_i64() {
        Some(id) => format!("/island/{id}"),
        None => "/".to_owned(),
    };
    Ok((Some(cookie), with_auth(&target, "github_join_ok")))
}

/// GitHub 给的注册时间，形如 `2011-01-25T18:44:36Z`，且是真实存在的日期时间（数据库转换时不会出错）。
fn valid_github_time(t: &str) -> bool {
    let b = t.as_bytes();
    let shape = b.len() == 20
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 | 16 => *c == b':',
            19 => *c == b'Z',
            _ => c.is_ascii_digit(),
        });
    if !shape {
        return false;
    }
    let num = |r: std::ops::Range<usize>| t[r].parse::<u32>().unwrap_or(u32::MAX);
    let (year, month, day) = (num(0..4), num(5..7), num(8..10));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    year >= 1970
        && (1..=days_in_month).contains(&day)
        && num(11..13) < 24
        && num(14..16) < 60
        && num(17..19) < 60
}

/// 开放注册。已绑定的 GitHub 直接登录；否则检查开关、GitHub 账号年龄与当日名额，在一个事务里
/// 建玩家、写绑定、记 `open_signups`、入驻并签发会话。任一步失败整体回滚。
async fn signup(state: &AppState, pending: &Pending, user: &GithubUser) -> ApiResult<Outcome> {
    const HOME: &str = "/";
    let back = |code: &str| Ok((None, with_auth(HOME, code)));
    if accounts::find_player(&state.pool, GITHUB, &user.subject())
        .await?
        .is_some()
    {
        return login(state, user, None).await;
    }
    let Some(limits) = state.open_signup else {
        return back("SIGNUP_CLOSED");
    };
    let nickname = match auth::clean_nickname(pending.nickname.as_deref().unwrap_or_default()) {
        Ok(n) => n,
        Err(e) => return redirect_on_client_error(e, HOME).map(|l| (None, l)),
    };
    // 没给注册时间或格式不对，一律当作太新。
    let Some(created) = user.created_at.as_deref().filter(|t| valid_github_time(t)) else {
        return back("GITHUB_TOO_NEW");
    };
    let mut tx = state.pool.begin().await?;
    let old_enough: bool =
        sqlx::query_scalar("SELECT $1::timestamptz <= now() - make_interval(days => $2)")
            .bind(created)
            .bind(limits.min_github_days.clamp(0, i32::MAX as i64) as i32)
            .fetch_one(&mut *tx)
            .await?;
    if !old_enough {
        return back("GITHUB_TOO_NEW");
    }
    // 名额计数串行化：同一时刻只有一个开放注册在数名额。
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('town_open_signup'))")
        .execute(&mut *tx)
        .await?;
    let today: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM open_signups
         WHERE created_at >= (date_trunc('day', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')",
    )
    .fetch_one(&mut *tx)
    .await?;
    if today >= limits.daily_limit {
        return back("SIGNUP_FULL");
    }
    let player = auth::create_player_in(&mut tx, nickname).await?;
    if let Err(e) = accounts::bind(&mut tx, player.id, GITHUB, &user.subject(), &user.login).await {
        return redirect_on_client_error(e, HOME).map(|l| (None, l));
    }
    sqlx::query("INSERT INTO open_signups (player_id, github_id) VALUES ($1, $2)")
        .bind(player.id)
        .bind(i64::try_from(user.id).unwrap_or(-1))
        .execute(&mut *tx)
        .await?;
    settle_and_sign_in(tx, state, &player).await
}

// ---------- 对 GitHub 的 HTTP 请求 ----------

/// GitHub 用户：数字 id 不可变，作为绑定的 subject；login 只用于展示。
#[derive(Deserialize)]
struct GithubUser {
    id: u64,
    login: String,
    /// GitHub 账号的注册时间，开放注册用来判断账号年龄。
    #[serde(default)]
    created_at: Option<String>,
}

impl GithubUser {
    fn subject(&self) -> String {
        self.id.to_string()
    }
}

/// 换令牌的回复。不实现 Debug，令牌不会被意外打印。
#[derive(Deserialize)]
struct TokenReply {
    access_token: Option<String>,
    error: Option<String>,
}

/// 进程内共用的 HTTP 客户端：10 秒超时、不跟随重定向、ring TLS。
pub(crate) fn http() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            install_tls_provider();
            reqwest::Client::builder()
                .timeout(HTTP_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .user_agent(concat!("town-server/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|e| eprintln!("GitHub HTTP 客户端初始化失败：{}", e.without_url()))
                .ok()
        })
        .as_ref()
}

/// 进程内只装一次，已装过时忽略。rustls 0.23.48 起把 ring 标为弃用（不支持后量子密钥交换）；
/// 与 town-mcp 一致，对身份提供方请求可以接受，换回 aws-lc-rs 只需改 Cargo 特性和这里。
#[allow(deprecated)]
fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// 只记录错误类别，不带 URL、请求体与响应体（其中可能有授权码、令牌或秘钥）。
fn log_http(step: &str, e: reqwest::Error) {
    eprintln!("GitHub {step}失败：{}", e.without_url());
}

/// 用授权码换访问令牌，读取用户后丢弃令牌。任何失败都只返回 Err(())。
async fn fetch_user(cfg: &GithubConfig, code: &str) -> Result<GithubUser, ()> {
    let client = http().ok_or(())?;
    let res = client
        .post(format!("{}/login/oauth/access_token", cfg.oauth_base))
        .header(header::ACCEPT, "application/json")
        .json(&json!({
            "client_id": cfg.client_id,
            "client_secret": cfg.client_secret,
            "code": code,
            "redirect_uri": cfg.callback_url,
        }))
        .send()
        .await
        .map_err(|e| log_http("换令牌请求", e))?;
    if !res.status().is_success() {
        eprintln!("GitHub 换令牌失败：HTTP {}", res.status().as_u16());
        return Err(());
    }
    let reply: TokenReply = res
        .json()
        .await
        .map_err(|e| log_http("换令牌回复解析", e))?;
    let Some(token) = reply.access_token.filter(|t| !t.is_empty()) else {
        // GitHub 的错误码形如 bad_verification_code，只保留安全字符。
        let reason: String = reply
            .error
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .take(64)
            .collect();
        eprintln!("GitHub 拒绝换令牌：{reason}");
        return Err(());
    };
    let res = client
        .get(format!("{}/user", cfg.api_base))
        .bearer_auth(&token)
        .header(header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| log_http("读取用户请求", e))?;
    drop(token);
    if !res.status().is_success() {
        eprintln!("GitHub 读取用户失败：HTTP {}", res.status().as_u16());
        return Err(());
    }
    res.json().await.map_err(|e| log_http("用户回复解析", e))
}

/// GitHub 用户名：1–39 位字母、数字和 `-`。
fn valid_github_login(login: &str) -> bool {
    (1..=39).contains(&login.len())
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// 按用户名查 GitHub 公开资料，返回 (数字 id, 用户名)。不带任何令牌（命令行 `admin link-github` 用）。
/// `api_base` 形如 `https://api.github.com`。
pub async fn lookup_github_user(api_base: &str, login: &str) -> Result<(i64, String), String> {
    if !valid_github_login(login) {
        return Err("GitHub 用户名只能是 1–39 位字母、数字和 -".to_owned());
    }
    let client = http().ok_or("HTTP 客户端初始化失败")?;
    let res = client
        .get(format!("{}/users/{login}", api_base.trim_end_matches('/')))
        .header(header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("请求 GitHub 失败：{}", e.without_url()))?;
    if res.status() == StatusCode::NOT_FOUND {
        return Err(format!("GitHub 上没有这个用户：{login}"));
    }
    if !res.status().is_success() {
        return Err(format!("GitHub 返回 HTTP {}", res.status().as_u16()));
    }
    let user: GithubUser = res
        .json()
        .await
        .map_err(|e| format!("GitHub 回复解析失败：{}", e.without_url()))?;
    let id = i64::try_from(user.id).map_err(|_| "GitHub 用户 ID 超出范围".to_owned())?;
    Ok((id, user.login))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(intent: Intent) -> Pending {
        Pending {
            state_hash: digest("s3cret-state"),
            intent,
            expires_at: 1_000,
            player_id: (intent == Intent::Bind).then_some(7),
            code: (intent == Intent::Join).then(|| "abc123".to_owned()),
            nickname: matches!(intent, Intent::Join | Intent::Signup).then(|| "阿木.x".to_owned()),
            return_to: None,
        }
    }

    #[test]
    fn return_to_only_accepts_consent_page_paths() {
        assert!(valid_return_to("/oauth/authorize?client_id=a&state=b"));
        for bad in [
            "https://evil",
            "//evil",
            "/island/1",
            "/oauth/authorize",
            "/oauth/authorize?\\evil",
            "/oauth/authorize?x=//evil",
            "/oauth/authorize?a b",
            "/oauth/authorize?a\r\nb",
        ] {
            assert!(!valid_return_to(bad), "{bad}");
        }
        assert!(!valid_return_to(&format!(
            "/oauth/authorize?x={}",
            "a".repeat(RETURN_TO_MAX)
        )));
    }

    #[test]
    fn return_to_survives_cookie_round_trip_for_login_only() {
        let mut p = sample(Intent::Login);
        p.return_to = Some("/oauth/authorize?client_id=a&state=b".to_owned());
        let back = Pending::decode(&p.encode()).unwrap();
        assert_eq!(back.return_to, p.return_to);
        // 旧格式（7 段）仍可解码。
        assert!(
            Pending::decode(&sample(Intent::Login).encode())
                .unwrap()
                .return_to
                .is_none()
        );
        // 非 login 意图不得带回跳；不合法的回跳路径被拒。
        let mut bind = sample(Intent::Bind);
        bind.return_to = p.return_to.clone();
        assert!(Pending::decode(&bind.encode()).is_none());
        let mut evil = sample(Intent::Login);
        evil.return_to = Some("//evil".to_owned());
        assert!(Pending::decode(&evil.encode()).is_none());
    }

    #[test]
    fn signup_intent_needs_nickname_and_nothing_else() {
        assert!(Pending::decode(&sample(Intent::Signup).encode()).is_some());
        let mut no_name = sample(Intent::Signup);
        no_name.nickname = None;
        assert!(Pending::decode(&no_name.encode()).is_none());
        let mut with_code = sample(Intent::Signup);
        with_code.code = Some("abc".to_owned());
        assert!(Pending::decode(&with_code.encode()).is_none());
    }

    #[test]
    fn github_time_format() {
        assert!(valid_github_time("2011-01-25T18:44:36Z"));
        assert!(valid_github_time("2012-02-29T23:59:59Z"));
        for bad in [
            "2011-02-30T00:00:00Z",
            "2011-02-29T00:00:00Z",
            "2011-13-01T00:00:00Z",
            "2011-00-10T00:00:00Z",
            "2011-04-31T00:00:00Z",
            "0000-01-01T00:00:00Z",
            "2011-01-25T24:00:00Z",
            "2011-01-25T18:60:00Z",
            "2011-01-25T18:44:60Z",
        ] {
            assert!(!valid_github_time(bad), "{bad}");
        }
        for bad in [
            "",
            "yesterday",
            "2011-01-25",
            "2011-01-25T18:44:36+08:00",
            "2011-01-25 18:44:36Z",
        ] {
            assert!(!valid_github_time(bad), "{bad}");
        }
    }

    #[test]
    fn admin_intent_carries_nothing_else() {
        let p = sample(Intent::Admin);
        assert_eq!(Pending::decode(&p.encode()).unwrap().intent, Intent::Admin);
        let mut with_player = sample(Intent::Admin);
        with_player.player_id = Some(7);
        assert!(Pending::decode(&with_player.encode()).is_none());
        let mut with_code = sample(Intent::Admin);
        with_code.code = Some("abc".to_owned());
        assert!(Pending::decode(&with_code.encode()).is_none());
        let mut with_return = sample(Intent::Admin);
        with_return.return_to = Some("/oauth/authorize?a=b".to_owned());
        assert!(Pending::decode(&with_return.encode()).is_none());
    }

    #[test]
    fn pending_cookie_round_trips_without_plain_state() {
        for intent in [
            Intent::Login,
            Intent::Bind,
            Intent::Join,
            Intent::Signup,
            Intent::Admin,
        ] {
            let p = sample(intent);
            let raw = p.encode();
            assert!(!raw.contains("s3cret-state"), "{raw}");
            assert!(
                raw.chars()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == '.'),
                "{raw}"
            );
            let back = Pending::decode(&raw).unwrap();
            assert_eq!(back.state_hash, p.state_hash);
            assert_eq!(back.intent, p.intent);
            assert_eq!(back.expires_at, p.expires_at);
            assert_eq!(back.player_id, p.player_id);
            assert_eq!(back.code, p.code);
            assert_eq!(back.nickname, p.nickname);
        }
    }

    #[test]
    fn pending_rejects_garbage_and_inconsistent_cookies() {
        for raw in ["", "garbage", "v2.aa.login.1...", "v1.zz.login.1..."] {
            assert!(Pending::decode(raw).is_none(), "{raw}");
        }
        // bind 必须带发起者，login 不能带。
        let mut p = sample(Intent::Bind);
        p.player_id = None;
        assert!(Pending::decode(&p.encode()).is_none());
        let mut p = sample(Intent::Login);
        p.player_id = Some(3);
        assert!(Pending::decode(&p.encode()).is_none());
        // join 必须带邀请码。
        let mut p = sample(Intent::Join);
        p.code = None;
        assert!(Pending::decode(&p.encode()).is_none());
    }

    #[test]
    fn state_must_match_and_not_be_expired() {
        let p = sample(Intent::Login);
        assert!(p.accepts("s3cret-state", 1_000));
        assert!(!p.accepts("s3cret-state", 1_001), "过期");
        assert!(!p.accepts("other", 500), "不符");
        assert!(!p.accepts("", 500));
        // 到期时间超过「现在 + 10 分钟」视为伪造。
        assert!(!p.accepts("s3cret-state", 1_000 - STATE_TTL_SECS - 1));
        assert!(p.accepts("s3cret-state", 1_000 - STATE_TTL_SECS));
        let mut huge = sample(Intent::Login);
        huge.expires_at = i64::MAX;
        assert!(!huge.accepts("s3cret-state", 1_000));
    }

    #[test]
    fn redirect_targets_stay_on_site() {
        assert_eq!(with_auth("/", "x"), "/?auth=x");
        assert_eq!(with_auth("/island/3", "x"), "/island/3?auth=x");
        assert_eq!(with_auth("/join?code=ab", "x"), "/join?code=ab&auth=x");
        assert_eq!(join_path("ab12"), "/join?code=ab12");
        assert_eq!(join_path("ab&auth=evil"), "/");
        assert_eq!(join_path("//evil.com"), "/");
        assert_eq!(join_path(""), "/");
    }
}
