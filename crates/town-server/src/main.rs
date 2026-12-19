//! town-server 入口。
//!
//! - `town-server`：启动服务（TOWN_DATABASE_URL、TOWN_ADDR、TOWN_WEB_DIR、TOWN_MAP_SEED）
//! - `town-server invite [数量]`：生成一次性邀请链接
//! - `town-server moderate hide|show <content_id>`：运营屏蔽 / 恢复一条留言或手记
//! - `town-server login-link <玩家 id>`：为玩家生成一次性登录链接（15 分钟内有效，用一次作废）
//!
//! GitHub 登录：同时设置 TOWN_GITHUB_CLIENT_ID 与 TOWN_GITHUB_CLIENT_SECRET 才启用；
//! 回调地址为 `<TOWN_PUBLIC_URL>/auth/github/callback`。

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
    state.github = town_server::GithubConfig::from_env(base);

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

    let web_dir = PathBuf::from(env_or("TOWN_WEB_DIR", "apps/web/dist"));
    let web_dir = web_dir.join("index.html").exists().then_some(web_dir);
    if web_dir.is_none() {
        eprintln!("未找到前端构建产物，只提供 /api/v1。先在 apps/web 运行 npm run build。");
    }
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("town-server listening on http://{addr}");
    axum::serve(listener, town_server::app(state, web_dir))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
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
