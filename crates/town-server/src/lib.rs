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
mod wonders;

use std::path::PathBuf;

use axum::Router;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::broadcast;

pub use accounts::GithubConfig;
pub use auth::create_invites;
pub use auth_github::lookup_github_user;
pub use content::moderate;
pub use wonders::purge_wonders;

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
    /// 用 GitHub 开放注册（不要邀请码）；None 表示关闭。只在 `github` 也启用时生效。由 main 从环境变量设置。
    pub open_signup: Option<OpenSignup>,
    /// 对外地址（`TOWN_PUBLIC_URL`，不带末尾 `/`）：OAuth 元数据、`/mcp` 的资源标识都由它推出。
    pub public_url: String,
    /// 远程 MCP 回调本机用的地址（`/mcp` 把工具调用转回自己的 `/api/v1`）。由 `main` 按实际监听端口设为
    /// `http://127.0.0.1:<端口>`；None（只在测试里不监听端口时）则 `/mcp` 返回 503。
    pub self_url: Option<String>,
    /// 是否接受新的奇观提案（`TOWN_WONDERS=1`）；已有的奇观不受影响。由 main 从环境变量设置。
    pub wonders_open: bool,
}

/// 奇观提交开关：只有 `TOWN_WONDERS` 去首尾空白后恰为 `1` 才打开。
pub fn wonders_open_from(lookup: impl Fn(&str) -> Option<String>) -> bool {
    lookup("TOWN_WONDERS").as_deref().map(str::trim) == Some("1")
}

/// 开放注册的限制：GitHub 账号至少注册满 `min_github_days` 天，全服每个 UTC 自然日最多
/// `daily_limit` 人这样入驻（邀请码入驻不计）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenSignup {
    pub daily_limit: i64,
    pub min_github_days: i64,
}

impl OpenSignup {
    pub const DEFAULT_DAILY_LIMIT: i64 = 20;
    pub const DEFAULT_MIN_GITHUB_DAYS: i64 = 30;

    /// `TOWN_OPEN_SIGNUP=1` 才开放；`TOWN_SIGNUP_DAILY_LIMIT`、`TOWN_SIGNUP_MIN_GITHUB_DAYS`
    /// 缺失或不是非负整数时用默认值。
    pub fn from_env() -> Option<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Option<Self> {
        if lookup("TOWN_OPEN_SIGNUP").as_deref().map(str::trim) != Some("1") {
            return None;
        }
        let num = |name: &str, default: i64| {
            lookup(name)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .filter(|n| *n >= 0)
                .unwrap_or(default)
        };
        Some(OpenSignup {
            daily_limit: num("TOWN_SIGNUP_DAILY_LIMIT", Self::DEFAULT_DAILY_LIMIT),
            min_github_days: num("TOWN_SIGNUP_MIN_GITHUB_DAYS", Self::DEFAULT_MIN_GITHUB_DAYS),
        })
    }
}

/// 清掉已处理或已过期的作品、奇观提案里的正文，返回清理的行数。`main` 定期调用；提交新提案时也会顺带清理。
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
        open_signup: None,
        public_url: DEFAULT_PUBLIC_URL.to_owned(),
        self_url: None,
        wonders_open: false,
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
        Some(dir) => router
            .route(
                "/admin",
                axum::routing::get(|| async { axum::response::Redirect::permanent("/admin/") }),
            )
            .nest_service("/admin/", spa_static(&dir)),
        None => router
            .route("/admin", axum::routing::any(admin_not_deployed))
            .route("/admin/", axum::routing::any(admin_not_deployed))
            .route("/admin/{*rest}", axum::routing::any(admin_not_deployed)),
    };
    let router = router.with_state(state);
    match web_dir {
        Some(dir) => router
            .fallback_service(spa_static(&dir))
            .layer(axum::middleware::from_fn(consent_page_headers)),
        None => router,
    }
}

/// 托管一个单页应用的构建产物（玩家网页或运营后台）。
///
/// `assets/` 只发真实存在的文件：缺了就是 404，不回落到首页。滚动发版时新旧容器同时在线，
/// 新首页引用的脚本可能被分到旧容器；若回首页 HTML，浏览器会拒绝执行它，页面只剩背景色。
/// 其余路径照旧：找不到文件就回首页，交给前端路由。
fn spa_static(dir: &std::path::Path) -> Router {
    use tower_http::services::{ServeDir, ServeFile};
    Router::new()
        .nest_service("/assets", ServeDir::new(dir.join("assets")))
        .fallback_service(ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html"))))
        .layer(axum::middleware::from_fn(static_cache_headers))
}

/// 静态文件的缓存头：带哈希的 `assets/` 文件内容随文件名变，长期缓存；
/// 缺失资源的 404 不许缓存，免得重叠期过后还卡在错误响应上；
/// 首页等其余文件每次回源确认，发版后立刻拿到新首页。
async fn static_cache_headers(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::http::{HeaderValue, header};
    let is_asset = req.uri().path().starts_with("/assets/");
    let mut res = next.run(req).await;
    let value = match (is_asset, res.status().is_success()) {
        (true, true) => "public, max-age=31536000, immutable",
        (true, false) => "no-store",
        (false, true) => "no-cache",
        (false, false) => "no-store",
    };
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    res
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

    fn signup(vars: &[(&str, &str)]) -> Option<OpenSignup> {
        let map: std::collections::HashMap<&str, &str> = vars.iter().copied().collect();
        OpenSignup::from_lookup(|n| map.get(n).map(|v| (*v).to_owned()))
    }

    #[test]
    fn wonders_switch_reads_exactly_1() {
        let open = |v: Option<&str>| {
            wonders_open_from(|n| (n == "TOWN_WONDERS").then(|| v.map(str::to_owned))?)
        };
        for v in ["1", " 1 "] {
            assert!(open(Some(v)), "{v:?}");
        }
        for v in [Some("true"), Some("0"), Some("11"), Some(""), None] {
            assert!(!open(v), "{v:?}");
        }
    }

    #[test]
    fn open_signup_from_env() {
        assert_eq!(signup(&[]), None);
        assert_eq!(signup(&[("TOWN_OPEN_SIGNUP", "0")]), None);
        assert_eq!(signup(&[("TOWN_OPEN_SIGNUP", "true")]), None);
        let defaults = OpenSignup {
            daily_limit: 20,
            min_github_days: 30,
        };
        assert_eq!(signup(&[("TOWN_OPEN_SIGNUP", "1")]), Some(defaults));
        assert_eq!(
            signup(&[
                ("TOWN_OPEN_SIGNUP", " 1 "),
                ("TOWN_SIGNUP_DAILY_LIMIT", "5"),
                ("TOWN_SIGNUP_MIN_GITHUB_DAYS", "90"),
            ]),
            Some(OpenSignup {
                daily_limit: 5,
                min_github_days: 90
            })
        );
        assert_eq!(
            signup(&[
                ("TOWN_OPEN_SIGNUP", "1"),
                ("TOWN_SIGNUP_DAILY_LIMIT", "-3"),
                ("TOWN_SIGNUP_MIN_GITHUB_DAYS", "abc"),
            ]),
            Some(defaults)
        );
    }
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
            open_signup: None,
            public_url: DEFAULT_PUBLIC_URL.to_owned(),
            self_url: None,
            wonders_open: false,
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
            open_signup: None,
            public_url: DEFAULT_PUBLIC_URL.to_owned(),
            self_url: None,
            wonders_open: false,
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

    async fn get_headers(router: &Router, uri: &str) -> (StatusCode, Option<String>, String) {
        let response = router
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let cache = response
            .headers()
            .get(axum::http::header::CACHE_CONTROL)
            .map(|v| v.to_str().unwrap().to_owned());
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, cache, String::from_utf8_lossy(&body).into_owned())
    }

    /// 滚动发版时新旧容器同时在线：新首页引用的脚本可能被分到旧容器。
    /// 缺失的 /assets/ 文件必须是不缓存的 404，不能拿首页 HTML 冒充脚本；
    /// 首页每次回源确认，带哈希的资源长期缓存。玩家网页和运营后台同一套规则。
    #[tokio::test]
    async fn missing_assets_are_uncached_404_not_spa() {
        let base = std::env::temp_dir().join(format!("town-assets-{}", std::process::id()));
        let web = base.join("web");
        let admin = base.join("admin");
        for (dir, name) in [(&web, "PLAYER"), (&admin, "ADMIN")] {
            std::fs::create_dir_all(dir.join("assets")).unwrap();
            std::fs::write(dir.join("index.html"), format!("{name} INDEX")).unwrap();
            std::fs::write(dir.join("assets/app-abc.js"), format!("{name} JS")).unwrap();
            std::fs::write(dir.join("favicon.png"), "PNG").unwrap();
        }
        let router = app_with_admin(lazy_state(), Some(web.clone()), Some(admin.clone()));
        let immutable = Some("public, max-age=31536000, immutable".to_owned());
        let no_cache = Some("no-cache".to_owned());
        let no_store = Some("no-store".to_owned());

        for (prefix, name) in [("", "PLAYER"), ("/admin", "ADMIN")] {
            assert_eq!(
                get_headers(&router, &format!("{prefix}/assets/app-abc.js")).await,
                (StatusCode::OK, immutable.clone(), format!("{name} JS")),
                "{prefix}"
            );
            for missing in ["/assets/app-old.js", "/assets/nested/x.css", "/assets/"] {
                let (status, cache, body) =
                    get_headers(&router, &format!("{prefix}{missing}")).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{prefix}{missing}");
                assert_eq!(cache, no_store, "{prefix}{missing}");
                assert!(!body.contains("INDEX"), "{prefix}{missing}: {body}");
            }
            assert_eq!(
                get_headers(&router, &format!("{prefix}/")).await,
                (StatusCode::OK, no_cache.clone(), format!("{name} INDEX")),
                "{prefix}"
            );
            assert_eq!(
                get_headers(&router, &format!("{prefix}/island/1")).await,
                (StatusCode::OK, no_cache.clone(), format!("{name} INDEX")),
                "{prefix}"
            );
            assert_eq!(
                get_headers(&router, &format!("{prefix}/favicon.png"))
                    .await
                    .1,
                no_cache,
                "{prefix}"
            );
        }
        // 接口自己的缓存头不被静态规则改写。
        assert_eq!(get_headers(&router, "/api/v1/health").await.1, None);
        std::fs::remove_dir_all(base).unwrap();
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
