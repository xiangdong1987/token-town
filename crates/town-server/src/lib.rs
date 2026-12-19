//! Token Town 权威服务端：身份、授权、HTTP 接口、数据库事务。规则全部来自 town-core。

pub mod accounts;
mod agent;
mod api;
mod auth;
mod auth_github;
mod commands;
mod content;
mod error;
mod proposals;

use std::path::PathBuf;

use axum::Router;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::broadcast;

pub use accounts::GithubConfig;
pub use auth::create_invites;
pub use content::moderate;

/// 本地开发默认数据库（compose.yaml 中的 PostgreSQL）。
pub const DEFAULT_DATABASE_URL: &str = "postgres://town:town@127.0.0.1:55432/town";
/// 构建版本：镜像构建时由 `TOWN_BUILD_SHA` 写入提交号，本地构建为 `dev`。
/// 健康检查返回它，发布流程据此确认新版本已经上线。
pub const BUILD_VERSION: &str = match option_env!("TOWN_BUILD_SHA") {
    Some(sha) => sha,
    None => "dev",
};
/// 首版只有一个世界。
const WORLD_NAME: &str = "default";

/// 广播缓冲：订阅者落后超过这么多条通知时收到 resync。
const EVENTS_CAPACITY: usize = 256;

/// 一座岛的版本在提交后变化。只带编号与版本，客户端据此重新拉取，不含余额等私人数据。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IslandChanged {
    pub world_id: i64,
    pub island_id: i64,
    pub version: i64,
}

/// 某位玩家的一个提案新建或状态变化。只带编号与状态，只推给该玩家自己的会话。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposalChanged {
    pub world_id: i64,
    pub player_id: i64,
    pub proposal_id: i64,
    pub status: &'static str,
}

/// 实时通知；只在事务提交成功后发送。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Island(IslandChanged),
    Proposal(ProposalChanged),
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub world_id: i64,
    pub map_seed: i64,
    /// 岛版本与提案状态变化通知；只在事务提交成功后发送。
    pub events: broadcast::Sender<Notice>,
    /// GitHub 登录配置；None 表示未启用，所有 GitHub 入口隐藏。由 main 从环境变量设置。
    pub github: Option<GithubConfig>,
}

pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new().max_connections(10).connect(url).await
}

/// 执行迁移并确保默认世界存在。已存在的世界保留原来的地图种子。
pub async fn prepare(pool: PgPool, map_seed: i64) -> Result<AppState, sqlx::Error> {
    sqlx::migrate!().run(&pool).await?;
    sqlx::query(
        "INSERT INTO worlds (name, map_seed) VALUES ($1, $2) ON CONFLICT (name) DO NOTHING",
    )
    .bind(WORLD_NAME)
    .bind(map_seed)
    .execute(&pool)
    .await?;
    let (world_id, map_seed): (i64, i64) =
        sqlx::query_as("SELECT id, map_seed FROM worlds WHERE name = $1")
            .bind(WORLD_NAME)
            .fetch_one(&pool)
            .await?;
    Ok(AppState {
        pool,
        world_id,
        map_seed,
        events: broadcast::channel(EVENTS_CAPACITY).0,
        github: None,
    })
}

/// 组装路由。web_dir 为前端构建产物目录，存在时一并托管。
pub fn app(state: AppState, web_dir: Option<PathBuf>) -> Router {
    let router = api::routes().with_state(state);
    match web_dir {
        Some(dir) => {
            let index = dir.join("index.html");
            router.fallback_service(
                tower_http::services::ServeDir::new(dir)
                    .fallback(tower_http::services::ServeFile::new(index)),
            )
        }
        None => router,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_reports_ok_and_rules_version() {
        let pool = PgPoolOptions::new()
            .connect_lazy(DEFAULT_DATABASE_URL)
            .unwrap();
        let state = AppState {
            pool,
            world_id: 1,
            map_seed: 1,
            events: broadcast::channel(1).0,
            github: None,
        };
        let response = app(state, None)
            .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "status": "ok",
                "rulesVersion": town_core::RULES_VERSION,
                "version": BUILD_VERSION,
            })
        );
    }
}
