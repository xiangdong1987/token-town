//! Token Town 权威服务端：身份、授权、HTTP 接口、数据库事务。规则全部来自 town-core。

pub mod accounts;
pub mod admin;
mod agent;
mod api;
mod artifacts;
mod auth;
mod auth_github;
pub mod award;
mod commands;
mod content;
mod error;
mod mcp;
mod oauth;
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
/// `prepare` 给的默认对外地址；`main` 用 `TOWN_PUBLIC_URL` 覆盖。
pub const DEFAULT_PUBLIC_URL: &str = "http://127.0.0.1:8080";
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
    /// 对外地址（`TOWN_PUBLIC_URL`，不带末尾 `/`）：OAuth 元数据、`/mcp` 的资源标识都由它推出。
    pub public_url: String,
    /// 远程 MCP 回调本机用的地址（`/mcp` 把工具调用转回自己的 `/api/v1`）。由 `main` 按实际监听端口设为
    /// `http://127.0.0.1:<端口>`；None（只在测试里不监听端口时）则 `/mcp` 返回 503。
    pub self_url: Option<String>,
}

/// 清掉已处理或已过期的作品提案里的正文，返回清理的行数。`main` 定期调用；提交新提案时也会顺带清理。
pub async fn purge_artifact_drafts(pool: &PgPool) -> Result<u64, sqlx::Error> {
    artifacts::purge_drafts(pool).await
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
        public_url: DEFAULT_PUBLIC_URL.to_owned(),
        self_url: None,
    })
}

/// 组装路由。web_dir 为前端构建产物目录，存在时一并托管。
pub fn app(state: AppState, web_dir: Option<PathBuf>) -> Router {
    app_with_admin(state, web_dir, None)
}

/// 同 [`app`]，admin_dir 为运营后台前端（apps/admin）构建产物目录，存在时挂在 /admin/ 下。
/// 不挂载时 /admin/ 返回 404，不落到玩家网页；/admin/v1 接口始终存在。
pub fn app_with_admin(
    state: AppState,
    web_dir: Option<PathBuf>,
    admin_dir: Option<PathBuf>,
) -> Router {
    let mut router = api::routes(&state).merge(admin::routes());
    router = match admin_dir {
        Some(dir) => {
            let index = dir.join("index.html");
            router
                .route(
                    "/admin",
                    axum::routing::get(|| async { axum::response::Redirect::permanent("/admin/") }),
                )
                .nest_service(
                    "/admin/",
                    tower_http::services::ServeDir::new(dir)
                        .fallback(tower_http::services::ServeFile::new(index)),
                )
        }
        None => router
            .route("/admin", axum::routing::any(admin_not_deployed))
            .route("/admin/", axum::routing::any(admin_not_deployed))
            .route("/admin/{*rest}", axum::routing::any(admin_not_deployed)),
    };
    let router = router.with_state(state);
    match web_dir {
        Some(dir) => {
            let index = dir.join("index.html");
            router
                .fallback_service(
                    tower_http::services::ServeDir::new(dir)
                        .fallback(tower_http::services::ServeFile::new(index)),
                )
                .layer(axum::middleware::from_fn(consent_page_headers))
        }
        None => router,
    }
}

/// 授权同意页（SPA 的 `/oauth/authorize`）禁止被嵌进别的页面，也不外泄来源地址。
async fn consent_page_headers(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let is_consent = req.uri().path().starts_with("/oauth/authorize");
    let mut res = next.run(req).await;
    if is_consent {
        use axum::http::{HeaderValue, header};
        let h = res.headers_mut();
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("frame-ancestors 'none'"),
        );
        h.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
    }
    res
}

async fn admin_not_deployed() -> axum::http::StatusCode {
    axum::http::StatusCode::NOT_FOUND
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
            public_url: DEFAULT_PUBLIC_URL.to_owned(),
            self_url: None,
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

    async fn get(router: &Router, uri: &str) -> (StatusCode, String) {
        let response = router
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    fn lazy_state() -> AppState {
        AppState {
            pool: PgPoolOptions::new()
                .connect_lazy(DEFAULT_DATABASE_URL)
                .unwrap(),
            world_id: 1,
            map_seed: 1,
            events: broadcast::channel(1).0,
            github: None,
            public_url: DEFAULT_PUBLIC_URL.to_owned(),
            self_url: None,
        }
    }

    #[tokio::test]
    async fn unknown_well_known_paths_are_404_not_spa() {
        let web = std::env::temp_dir().join(format!("town-wk-{}", std::process::id()));
        std::fs::create_dir_all(&web).unwrap();
        std::fs::write(web.join("index.html"), "PLAYER INDEX").unwrap();
        let router = app(lazy_state(), Some(web.clone()));
        for uri in [
            "/.well-known/openid-configuration",
            "/.well-known/oauth-authorization-server/mcp",
            "/.well-known/a/b",
            "/.well-known/",
        ] {
            let (status, body) = get(&router, uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
            assert!(!body.contains("PLAYER INDEX"), "{uri}");
        }
        // 两个 OAuth 元数据路由照常返回 JSON。
        for uri in [
            "/.well-known/oauth-protected-resource",
            "/.well-known/oauth-protected-resource/mcp",
            "/.well-known/oauth-authorization-server",
        ] {
            let (status, body) = get(&router, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(body.starts_with('{'), "{uri}: {body}");
        }
        // 普通页面仍落到网页。
        assert_eq!(get(&router, "/island/1").await.1, "PLAYER INDEX");
        std::fs::remove_dir_all(web).unwrap();
    }

    #[tokio::test]
    async fn admin_frontend_and_api_share_the_prefix() {
        let dir = std::env::temp_dir().join(format!("town-admin-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), "ADMIN INDEX").unwrap();
        std::fs::write(dir.join("assets/app.js"), "ADMIN JS").unwrap();
        let web = std::env::temp_dir().join(format!("town-web-{}", std::process::id()));
        std::fs::create_dir_all(&web).unwrap();
        std::fs::write(web.join("index.html"), "PLAYER INDEX").unwrap();

        let router = app_with_admin(lazy_state(), Some(web.clone()), Some(dir.clone()));
        assert_eq!(
            get(&router, "/admin/").await,
            (StatusCode::OK, "ADMIN INDEX".into())
        );
        assert_eq!(get(&router, "/admin/assets/app.js").await.1, "ADMIN JS");
        assert_eq!(get(&router, "/admin/members/3").await.1, "ADMIN INDEX");
        assert_eq!(
            get(&router, "/admin").await.0,
            StatusCode::PERMANENT_REDIRECT
        );
        let (status, body) = get(&router, "/admin/v1/me").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.contains("ADMIN_UNAUTHORIZED"), "{body}");
        assert_eq!(
            get(&router, "/admin/v1/nope").await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(get(&router, "/somewhere").await.1, "PLAYER INDEX");

        // 未部署后台前端：/admin/ 是 404，不落到玩家网页。
        let router = app_with_admin(lazy_state(), Some(web.clone()), None);
        assert_eq!(get(&router, "/admin/").await.0, StatusCode::NOT_FOUND);
        assert_eq!(
            get(&router, "/admin/members/3").await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            get(&router, "/admin/v1/me").await.0,
            StatusCode::UNAUTHORIZED
        );
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(web).unwrap();
    }
}
