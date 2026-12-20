//! 发奖：`town-server award` 给合并 PR 的作者发游戏币。
//!
//! 先向 GitHub 读取 PR（只读公开信息），再在一个事务里写一条 `award` 处置记录、一行 `pr_award`
//! 账本、增加余额、写一行 `pr_awards`。同一仓库同一 PR 只发一次，由 `pr_awards` 主键保证：
//! 并发的两次发放（哪怕来自两个进程）只有一次提交成功，另一次整个回滚。

use std::fmt;

use reqwest::header;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

use crate::accounts::GITHUB;
use crate::auth::digest;

/// 单笔发奖上限，沿用调整单。
pub const MAX_AWARD: i64 = crate::admin::actions::MAX_ADJUST;
/// 未设置 `TOWN_CONTRIB_REPO` 时的贡献仓库。
pub const DEFAULT_CONTRIB_REPO: &str = "xiangdong1987/token-town";
const MAX_REASON_CHARS: usize = 500;

pub const USAGE: &str =
    "用法：town-server award <PR 编号> <金额 1–100000> --admin <运营用户名> [--reason <说明>]";

/// 从 GitHub 读到的 PR。`repo` 为小写的 `owner/name`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub merged: bool,
    /// 作者的 GitHub 数字编号，不随改名变化；按它找绑定的玩家。
    pub author_id: i64,
    /// 作者当前的用户名，只用于记录与提示。
    pub author_login: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwardOutcome {
    pub player_id: i64,
    pub nickname: String,
    pub amount: i64,
    /// 发放后的余额。
    pub balance: i64,
    /// 本次处置记录编号。
    pub action_id: i64,
}

#[derive(Debug)]
pub enum AwardError {
    PrNotFound,
    NotMerged,
    AuthorNotBound {
        login: String,
    },
    NotMember,
    AlreadyAwarded {
        action_id: i64,
    },
    /// 金额不在 1..=100 000，或发放后余额超出上限。
    InvalidAmount,
    /// 不是未停用的 operator 账号。
    AdminNotFound,
    /// 仓库名不是 `owner/name`。
    InvalidRepo,
    /// 说明超过 500 字。
    InvalidReason,
    Github(String),
    Db(sqlx::Error),
}

impl fmt::Display for AwardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AwardError::PrNotFound => write!(f, "找不到这个 PR：检查编号和 TOWN_CONTRIB_REPO"),
            AwardError::NotMerged => write!(f, "这个 PR 还没有合并，不能发奖"),
            AwardError::AuthorNotBound { login } => write!(
                f,
                "PR 作者 {login} 尚未绑定游戏账号：请对方先在游戏里绑定 GitHub"
            ),
            AwardError::NotMember => write!(f, "PR 作者绑定的玩家尚未入驻本世界"),
            AwardError::AlreadyAwarded { action_id } => {
                write!(f, "这个 PR 已经发过奖（处置记录 #{action_id}），不重复发放")
            }
            AwardError::InvalidAmount => write!(
                f,
                "金额须为 1 到 {MAX_AWARD} 的整数，且发放后余额不超过上限"
            ),
            AwardError::AdminNotFound => {
                write!(f, "找不到这个运营账号，或它已停用、不是 operator")
            }
            AwardError::InvalidRepo => write!(f, "仓库须写成 owner/name，只含字母、数字和 . _ -"),
            AwardError::InvalidReason => write!(f, "说明最多 {MAX_REASON_CHARS} 字"),
            AwardError::Github(msg) => write!(f, "读取 GitHub 失败：{msg}"),
            AwardError::Db(e) => write!(f, "数据库出错：{e}"),
        }
    }
}

impl std::error::Error for AwardError {}

impl From<sqlx::Error> for AwardError {
    fn from(e: sqlx::Error) -> Self {
        AwardError::Db(e)
    }
}

/// `TOWN_GITHUB_TOKEN` 的值去掉首尾空白（复制粘贴常带换行）；空白或未设置都当作没有令牌。
pub fn normalize_token(raw: Option<String>) -> Option<String> {
    raw.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// 校验并规范化 `owner/name`：GitHub 合法字符，返回小写。不合法返回 None。
pub fn normalize_repo(raw: &str) -> Option<String> {
    let (owner, name) = raw.split_once('/')?;
    let owner_ok = (1..=39).contains(&owner.len())
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let name_ok = (1..=100).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && name != "."
        && name != "..";
    (owner_ok && name_ok).then(|| format!("{owner}/{name}").to_ascii_lowercase())
}

/// GitHub 用户名：字母、数字、连字符，1–39 位。
fn valid_login(login: &str) -> bool {
    (1..=39).contains(&login.len())
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[derive(Deserialize)]
struct PrReply {
    title: String,
    merged: Option<bool>,
    merged_at: Option<String>,
    user: Option<UserReply>,
}

#[derive(Deserialize)]
struct UserReply {
    id: i64,
    login: String,
}

/// `GET {api_base}/repos/{repo}/pulls/{number}`。令牌只放进 Authorization 头，不进日志与错误说明。
pub async fn fetch_pr(
    repo: &str,
    number: u64,
    token: Option<&str>,
    api_base: &str,
) -> Result<PullRequest, AwardError> {
    let repo = normalize_repo(repo).ok_or(AwardError::InvalidRepo)?;
    if number == 0 {
        return Err(AwardError::PrNotFound);
    }
    let client = crate::auth_github::http()
        .ok_or_else(|| AwardError::Github("HTTP 客户端初始化失败".to_owned()))?;
    let url = format!(
        "{}/repos/{repo}/pulls/{number}",
        api_base.trim_end_matches('/')
    );
    let mut req = client
        .get(url)
        .header(header::USER_AGENT, "token-town")
        .header(header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }
    let res = req
        .send()
        .await
        .map_err(|e| AwardError::Github(format!("连接失败（{}）", e.without_url())))?;
    let status = res.status().as_u16();
    match status {
        200 => {}
        404 => return Err(AwardError::PrNotFound),
        401 => {
            return Err(AwardError::Github(
                "HTTP 401，令牌无效：检查 TOWN_GITHUB_TOKEN".to_owned(),
            ));
        }
        403 | 429 => {
            return Err(AwardError::Github(format!(
                "HTTP {status}，被拒绝或触发限流：稍后重试，或设置 TOWN_GITHUB_TOKEN 提高限额"
            )));
        }
        500..=599 => {
            return Err(AwardError::Github(format!(
                "HTTP {status}，GitHub 暂时不可用，稍后重试"
            )));
        }
        _ => {
            return Err(AwardError::Github(format!(
                "HTTP {status}，意外的回复（仓库改名或迁移时会重定向；改 TOWN_CONTRIB_REPO 前先看运营手册「仓库改名」，否则同一 PR 可能重复发奖）"
            )));
        }
    }
    let body = res
        .bytes()
        .await
        .map_err(|e| AwardError::Github(format!("读取回复失败（{}）", e.without_url())))?;
    let reply: PrReply = serde_json::from_slice(&body)
        .map_err(|e| AwardError::Github(format!("回复格式不对（{e}）")))?;
    let user = reply.user.ok_or_else(|| {
        AwardError::Github("PR 没有作者信息（作者账号可能已删除），无法确定发给谁".to_owned())
    })?;
    if user.id <= 0 || !valid_login(&user.login) {
        return Err(AwardError::Github("回复里的作者信息不合法".to_owned()));
    }
    Ok(PullRequest {
        repo,
        number,
        title: reply.title,
        merged: reply.merged.unwrap_or(reply.merged_at.is_some()),
        author_id: user.id,
        author_login: user.login,
    })
}

/// 给 PR 作者发奖。任何一项检查不通过都不写任何数据；成功时一次提交处置记录、账本、余额与发奖记录。
pub async fn award(
    pool: &PgPool,
    world_id: i64,
    pr: &PullRequest,
    amount: i64,
    admin: &str,
    reason: Option<&str>,
) -> Result<AwardOutcome, AwardError> {
    if !(1..=MAX_AWARD).contains(&amount) {
        return Err(AwardError::InvalidAmount);
    }
    let repo = normalize_repo(&pr.repo).ok_or(AwardError::InvalidRepo)?;
    let number = i64::try_from(pr.number)
        .ok()
        .filter(|n| *n > 0)
        .ok_or(AwardError::PrNotFound)?;
    if !pr.merged {
        return Err(AwardError::NotMerged);
    }
    let reason = match reason.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) if r.chars().count() > MAX_REASON_CHARS => return Err(AwardError::InvalidReason),
        Some(r) => r.to_owned(),
        None => format!("合并贡献 PR #{number}"),
    };

    let mut tx = pool.begin().await?;
    let admin_id: i64 = sqlx::query_scalar(
        "SELECT id FROM admin_users WHERE username = $1 AND role = 'operator' AND disabled_at IS NULL",
    )
    .bind(admin)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AwardError::AdminNotFound)?;
    // 按不可变的数字编号找人，不按会变的用户名。
    let player_id: i64 = sqlx::query_scalar(
        "SELECT player_id FROM external_identities WHERE provider = $1 AND subject = $2",
    )
    .bind(GITHUB)
    .bind(pr.author_id.to_string())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AwardError::AuthorNotBound {
        login: pr.author_login.clone(),
    })?;
    // 锁成员行：与调整单、玩家的经济写入是同一把锁。
    let (balance, nickname): (i32, String) = sqlx::query_as(
        "SELECT m.balance, p.nickname FROM memberships m JOIN players p ON p.id = m.player_id
         WHERE m.world_id = $1 AND m.player_id = $2 FOR UPDATE OF m",
    )
    .bind(world_id)
    .bind(player_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AwardError::NotMember)?;
    if let Some(action_id) = awarded(&mut tx, &repo, number).await? {
        return Err(AwardError::AlreadyAwarded { action_id });
    }
    let after = i64::from(balance) + amount;
    if after > i64::from(i32::MAX) {
        return Err(AwardError::InvalidAmount);
    }

    let payload = json!({
        "repo": repo,
        "pr": number,
        "title": pr.title,
        "authorLogin": pr.author_login,
        "authorId": pr.author_id,
        "amount": amount,
    });
    let write = async {
        let action_id: i64 = sqlx::query_scalar(
            "INSERT INTO admin_actions (admin_id, world_id, action, target_player_id, reason, payload, idempotency_key, payload_hash)
             VALUES ($1, $2, 'award', $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(admin_id)
        .bind(world_id)
        .bind(player_id)
        .bind(&reason)
        .bind(&payload)
        .bind(format!("award:{repo}#{number}"))
        .bind(digest(&payload.to_string()))
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO ledger (command_id, admin_action_id, world_id, player_id, delta, reason, balance_after)
             VALUES (NULL, $1, $2, $3, $4, 'pr_award', $5)",
        )
        .bind(action_id)
        .bind(world_id)
        .bind(player_id)
        .bind(amount as i32)
        .bind(after as i32)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE memberships SET balance = $1 WHERE world_id = $2 AND player_id = $3")
            .bind(after as i32)
            .bind(world_id)
            .bind(player_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO pr_awards (repo, pr_number, admin_action_id, player_id, amount)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&repo)
        .bind(number)
        .bind(action_id)
        .bind(player_id)
        .bind(amount as i32)
        .execute(&mut *tx)
        .await?;
        Ok::<_, sqlx::Error>(action_id)
    };
    let action_id = match write.await {
        Ok(id) => id,
        Err(e) if is_unique_violation(&e) => {
            // 另一次发放抢先提交（同一 PR 的发奖记录或同一运营的幂等键）：本次整个回滚，按那一次回答。
            tx.rollback().await?;
            let mut conn = pool.acquire().await?;
            return match awarded(&mut conn, &repo, number).await? {
                Some(action_id) => Err(AwardError::AlreadyAwarded { action_id }),
                None => Err(AwardError::Db(e)),
            };
        }
        Err(e) => return Err(e.into()),
    };
    tx.commit().await?;
    Ok(AwardOutcome {
        player_id,
        nickname,
        amount,
        balance: after,
        action_id,
    })
}

async fn awarded(
    conn: &mut sqlx::PgConnection,
    repo: &str,
    number: i64,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT admin_action_id FROM pr_awards WHERE repo = $1 AND pr_number = $2")
        .bind(repo)
        .bind(number)
        .fetch_optional(conn)
        .await
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
}

/// 命令行参数（`award` 之后的部分）。
#[derive(Debug, PartialEq, Eq)]
pub struct AwardArgs {
    pub number: u64,
    pub amount: i64,
    pub admin: String,
    pub reason: Option<String>,
}

/// 解析 `<PR 编号> <金额> --admin <用户名> [--reason <说明>]`；任何不合法都返回 [`USAGE`]。
pub fn parse_args(args: &[String]) -> Result<AwardArgs, &'static str> {
    let mut positional = Vec::new();
    let mut admin = None;
    let mut reason = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--admin" => &mut admin,
            "--reason" => &mut reason,
            s if s.starts_with("--") => return Err(USAGE),
            _ => {
                positional.push(arg);
                continue;
            }
        };
        if slot.is_some() {
            return Err(USAGE);
        }
        *slot = Some(it.next().ok_or(USAGE)?.clone());
    }
    let [number, amount] = positional[..] else {
        return Err(USAGE);
    };
    let number: u64 = number
        .parse()
        .ok()
        .filter(|n| *n > 0 && i64::try_from(*n).is_ok())
        .ok_or(USAGE)?;
    let amount: i64 = amount
        .parse()
        .ok()
        .filter(|a| (1..=MAX_AWARD).contains(a))
        .ok_or(USAGE)?;
    Ok(AwardArgs {
        number,
        amount,
        admin: admin.ok_or(USAGE)?,
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn repo_names_are_validated_and_lowercased() {
        assert_eq!(
            normalize_repo("XiangDong1987/Token-Town").as_deref(),
            Some("xiangdong1987/token-town")
        );
        assert_eq!(normalize_repo("a/b.c_d-e").as_deref(), Some("a/b.c_d-e"));
        for bad in [
            "", "x", "/x", "x/", "a/b/c", "a b/c", "a/..", "a/.", "a_b/c", "a/b?x=1", "a/b#1",
            "a/%2e%2e",
        ] {
            assert_eq!(normalize_repo(bad), None, "{bad}");
        }
        assert_eq!(normalize_repo(&format!("{}/x", "a".repeat(40))), None);
    }

    #[test]
    fn github_token_is_trimmed_and_blank_means_unset() {
        assert_eq!(normalize_token(None), None);
        assert_eq!(normalize_token(Some(String::new())), None);
        assert_eq!(normalize_token(Some("  \n".into())), None);
        assert_eq!(
            normalize_token(Some(" ghp_abc\n".into())).as_deref(),
            Some("ghp_abc")
        );
    }

    #[test]
    fn parses_award_args() {
        assert_eq!(
            parse_args(&args(&["12", "50", "--admin", "ops"])),
            Ok(AwardArgs {
                number: 12,
                amount: 50,
                admin: "ops".into(),
                reason: None
            })
        );
        assert_eq!(
            parse_args(&args(&[
                "--reason", "首图", "12", "--admin", "ops", "100000"
            ])),
            Ok(AwardArgs {
                number: 12,
                amount: 100_000,
                admin: "ops".into(),
                reason: Some("首图".into())
            })
        );
    }

    #[test]
    fn rejects_bad_award_args() {
        for bad in [
            &[][..],
            &["12"],
            &["12", "50"],
            &["12", "50", "--admin"],
            &["0", "50", "--admin", "ops"],
            &["-1", "50", "--admin", "ops"],
            &["x", "50", "--admin", "ops"],
            &["9223372036854775808", "50", "--admin", "ops"],
            &["99999999999999999999", "50", "--admin", "ops"],
            &["12", "0", "--admin", "ops"],
            &["12", "-5", "--admin", "ops"],
            &["12", "100001", "--admin", "ops"],
            &["12", "1.5", "--admin", "ops"],
            &["12", "99999999999999999999", "--admin", "ops"],
            &["12", "50", "--admin", "a", "--admin", "b"],
            &["12", "50", "--admin", "ops", "--force"],
            &["12", "50", "7", "--admin", "ops"],
        ] {
            assert_eq!(parse_args(&args(bad)), Err(USAGE), "{bad:?}");
        }
    }
}
