//! town-server 入口。
//!
//! - `town-server`：启动服务（TOWN_DATABASE_URL、TOWN_ADDR、TOWN_WEB_DIR、TOWN_MAP_SEED）
//! - `town-server invite [数量]`：生成一次性邀请链接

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
    let state = town_server::prepare(pool, map_seed).await?;

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("invite") {
        let count: usize = args.get(1).map(|n| n.parse()).transpose()?.unwrap_or(1);
        let base = env_or("TOWN_PUBLIC_URL", &format!("http://{addr}"));
        for code in town_server::create_invites(&state.pool, count).await? {
            println!("{base}/join?code={code}");
        }
        return Ok(());
    }

    let web_dir = PathBuf::from(env_or("TOWN_WEB_DIR", "apps/web/dist"));
    let web_dir = web_dir.join("index.html").exists().then_some(web_dir);
    if web_dir.is_none() {
        eprintln!("未找到前端构建产物，只提供 /api/v1。先在 apps/web 运行 npm run build。");
    }
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("town-server listening on http://{addr}");
    axum::serve(listener, town_server::app(state, web_dir)).await?;
    Ok(())
}
