//! town-server 入口。
//!
//! - `town-server`：启动服务（TOWN_DATABASE_URL、TOWN_ADDR、TOWN_WEB_DIR、TOWN_MAP_SEED）
//! - `town-server invite [数量]`：生成一次性邀请链接
//! - `town-server moderate hide|show <content_id>`：运营屏蔽 / 恢复一条留言或手记
//! - `town-server login-link <玩家 id>`：为玩家生成一次性登录链接（15 分钟内有效，用一次作废）
//! - `town-server admin create <用户名> [viewer|operator]`：新建运营后台账号，打印密码与 TOTP 链接
//! - `town-server admin reset <用户名>`：重置运营账号的密码与 TOTP，撤销其会话
//! - `town-server admin disable <用户名>`：停用运营账号，撤销其会话
//! - `town-server admin link-github <用户名> <GitHub 用户名>`：允许这个 GitHub 账号登录运营后台（仍要验证码）
//! - `town-server admin unlink-github <用户名>`：解除 GitHub 绑定
//! - `town-server award <PR 编号> <金额> --admin <运营用户名> [--reason <说明>]`：给合并 PR 的作者发奖
//!   （仓库 TOWN_CONTRIB_REPO，默认 xiangdong1987/token-town；可选 TOWN_GITHUB_TOKEN 提高限额；
//!   API 基址 TOWN_GITHUB_API_BASE）。同一 PR 只发一次
//!
//! 运营后台前端：设置 TOWN_ADMIN_DIR（apps/admin 的构建产物）后挂在 /admin/ 下。
//!
//! GitHub 登录：同时设置 TOWN_GITHUB_CLIENT_ID 与 TOWN_GITHUB_CLIENT_SECRET 才启用；
//! 回调地址为 `<TOWN_PUBLIC_URL>/auth/github/callback`。
//! 设置 TOWN_OPEN_SIGNUP=1 后可以不要邀请码、直接用 GitHub 入驻（TOWN_SIGNUP_DAILY_LIMIT 默认 20、
//! TOWN_SIGNUP_MIN_GITHUB_DAYS 默认 30）。
//!
//! 岛上奇观：设置 TOWN_WONDERS=1 后才接受新的奇观提案（默认关闭，见 docs/deploy.md）。

use std::path::PathBuf;

/// 默认只监听本机。
const DEFAULT_ADDR: &str = "127.0.0.1:8080";
/// 固定地图种子，保证本地环境可复现。
const DEFAULT_MAP_SEED: i64 = 20261218;

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db_url = env_or("TOWN_DATABASE_URL", town_server::DEFAULT_DATABASE_URL);
    let map_seed: i64 = env_or("TOWN_MAP_SEED", &DEFAULT_MAP_SEED.to_string()).parse()?;
    let addr = env_or("TOWN_ADDR", DEFAULT_ADDR);
    let pool = town_server::connect(&db_url).await?;
    let mut state = town_server::prepare(pool, map_seed).await?;
    let base = env_or("TOWN_PUBLIC_URL", &format!("http://{addr}"));
    let base = base.trim_end_matches('/');
    state.public_url = base.to_owned();
    state.github = town_server::GithubConfig::from_env(base);
    state.open_signup = town_server::OpenSignup::from_env();
    state.wonders_open = town_server::wonders_open_from(|name| std::env::var(name).ok());
    if let Some(o) = state.open_signup {
        if state.github.is_some() {
            eprintln!(
                "已开放 GitHub 注册：每天最多 {} 人，GitHub 账号至少注册 {} 天",
                o.daily_limit, o.min_github_days
            );
        } else {
            eprintln!("TOWN_OPEN_SIGNUP=1 但没有配置 GitHub 登录，开放注册不生效");
        }
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("invite") {
        let count: usize = args.get(1).map(|n| n.parse()).transpose()?.unwrap_or(1);
        for code in town_server::create_invites(&state.pool, count).await? {
            println!("{base}/join?code={code}");
        }
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("login-link") {
        const USAGE: &str = "用法：town-server login-link <玩家 id>";
        let id: i64 = args.get(1).ok_or(USAGE)?.parse().map_err(|_| USAGE)?;
        let Some(token) = town_server::accounts::create_login_link(&state.pool, id).await? else {
            return Err(format!("找不到玩家 {id}").into());
        };
        println!("{base}/login?token={token}");
        eprintln!("15 分钟内有效，用一次即作废。");
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("moderate") {
        let hide = match args.get(1).map(String::as_str) {
            Some("hide") => true,
            Some("show") => false,
            _ => return Err("用法：town-server moderate hide|show <content_id>".into()),
        };
        let id: i64 = args
            .get(2)
            .ok_or("用法：town-server moderate hide|show <content_id>")?
            .parse()?;
        if !town_server::moderate(&state.pool, id, hide).await? {
            return Err(if hide {
                format!("找不到内容 {id}")
            } else {
                format!("找不到内容 {id}，或它不是被运营屏蔽（removed）的状态，未做任何改动")
            }
            .into());
        }
        println!(
            "内容 {id} 已{}",
            if hide {
                "屏蔽（removed）"
            } else {
                "恢复（visible）"
            }
        );
        return Ok(());
    }

    if args.first().map(String::as_str) == Some("admin") {
        return admin_command(&state.pool, &args[1..]).await;
    }
    if args.first().map(String::as_str) == Some("award") {
        award_command(&state, &args[1..]).await;
    }

    let web_dir = PathBuf::from(env_or("TOWN_WEB_DIR", "apps/web/dist"));
    let web_dir = web_dir.join("index.html").exists().then_some(web_dir);
    if web_dir.is_none() {
        eprintln!("未找到前端构建产物，只提供 /api/v1。先在 apps/web 运行 npm run build。");
    }
    let admin_dir = std::env::var_os("TOWN_ADMIN_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|dir| dir.join("index.html").exists());
    if admin_dir.is_some() {
        eprintln!("运营后台前端挂在 /admin/");
    }
    eprintln!(
        "奇观提交：{}",
        if state.wonders_open {
            "已开放"
        } else {
            "未开放（TOWN_WONDERS=1 打开）"
        }
    );
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    // 远程 MCP 的工具带着玩家的 Bearer 回调本机 /api/v1：走回环地址与实际监听端口，不出本机。
    state.self_url = Some(format!(
        "http://127.0.0.1:{}",
        listener.local_addr()?.port()
    ));
    // 定期清掉已处理 / 已过期作品、奇观提案里的正文（提交新的这两种提案时也会顺带清理），
    // 以及拆除奇观保留期已过的图集。
    let purge_pool = state.pool.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            tick.tick().await;
            if let Err(e) = town_server::purge_artifact_drafts(&purge_pool).await {
                eprintln!("清理提案草稿失败：{e}");
            }
            if let Err(e) = town_server::purge_wonders(&purge_pool).await {
                eprintln!("清除奇观图集失败：{e}");
            }
        }
    });
    println!("town-server listening on http://{addr}");
    axum::serve(
        listener,
        town_server::app_with_admin(state, web_dir, admin_dir),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

const ADMIN_USAGE: &str = "用法：town-server admin create <用户名> [viewer|operator] | admin reset <用户名> | admin disable <用户名> | admin link-github <用户名> <GitHub 用户名> | admin unlink-github <用户名>";

/// 运营账号管理。密码与 TOTP 密钥只在这里显示一次，库里只存密码摘要。
async fn admin_command(
    pool: &sqlx::PgPool,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    use town_server::admin::{
        Role, create_admin, disable_admin, link_github, reset_admin, unlink_github,
    };
    let name = args.get(1).ok_or(ADMIN_USAGE)?;
    let creds = match args.first().map(String::as_str) {
        Some("create") => {
            let role = match args.get(2) {
                None => Role::Viewer,
                Some(r) => Role::parse(r).ok_or(ADMIN_USAGE)?,
            };
            let creds = create_admin(pool, name, role).await?;
            println!("已新建运营账号 {name}（{}）", role.as_str());
            creds
        }
        Some("reset") => {
            let creds = reset_admin(pool, name).await?;
            println!("已重置运营账号 {name}，旧密码、旧验证器和所有会话已作废");
            creds
        }
        Some("disable") => {
            disable_admin(pool, name).await?;
            println!("已停用运营账号 {name}，所有会话已作废；用 admin reset 可重新启用");
            return Ok(());
        }
        Some("link-github") => {
            let login = args.get(2).ok_or(ADMIN_USAGE)?;
            let api_base = std::env::var("TOWN_GITHUB_API_BASE")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "https://api.github.com".to_owned());
            let (id, login) = town_server::lookup_github_user(&api_base, login).await?;
            link_github(pool, name, id, &login).await?;
            println!("已把运营账号 {name} 绑到 GitHub @{login}（ID {id}）；登录时仍要填验证码");
            return Ok(());
        }
        Some("unlink-github") => {
            unlink_github(pool, name).await?;
            println!("已解除运营账号 {name} 的 GitHub 绑定");
            return Ok(());
        }
        _ => return Err(ADMIN_USAGE.into()),
    };
    println!("密码：{}", creds.password);
    println!("TOTP 密钥：{}", creds.totp_base32());
    println!("验证器链接：{}", creds.otpauth_uri());
    eprintln!(
        "以上信息只显示这一次。请存进密码管理器，并把验证器链接（或密钥）添加到手机验证器 App。"
    );
    Ok(())
}

/// 给合并 PR 的作者发奖，结束进程：成功退出码 0，参数错误 2，其他失败 1。
/// 只向 GitHub 读取公开的 PR 信息，不需要配置 GitHub 登录；`TOWN_GITHUB_TOKEN` 只放进请求头，从不打印。
async fn award_command(state: &town_server::AppState, args: &[String]) -> ! {
    use town_server::award::{
        self, DEFAULT_CONTRIB_REPO, fetch_pr, normalize_repo, normalize_token, parse_args,
    };
    let args = match parse_args(args) {
        Ok(a) => a,
        Err(usage) => {
            eprintln!("{usage}");
            std::process::exit(2);
        }
    };
    let repo = env_or("TOWN_CONTRIB_REPO", DEFAULT_CONTRIB_REPO);
    let Some(repo) = normalize_repo(&repo) else {
        eprintln!("TOWN_CONTRIB_REPO 须写成 owner/name，只含字母、数字和 . _ -");
        std::process::exit(1);
    };
    let token = normalize_token(std::env::var("TOWN_GITHUB_TOKEN").ok());
    let api_base = std::env::var("TOWN_GITHUB_API_BASE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| town_server::accounts::DEFAULT_GITHUB_API_BASE.to_owned());
    let result = async {
        let pr = fetch_pr(&repo, args.number, token.as_deref(), &api_base).await?;
        award::award(
            &state.pool,
            state.world_id,
            &pr,
            args.amount,
            &args.admin,
            args.reason.as_deref(),
        )
        .await
    }
    .await;
    match result {
        Ok(out) => {
            println!(
                "已给 {} 发放 {} 币，余额 {}（处置记录 #{}）",
                out.nickname, out.amount, out.balance, out.action_id
            );
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// 收到 Ctrl-C 或 SIGTERM（docker stop）时停止接受新连接，等进行中的请求处理完再退出。
/// 升级时反向代理借此把新请求转给另一个实例，不会中断正在处理的请求。
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    eprintln!("收到停止信号，处理完进行中的请求后退出");
}
