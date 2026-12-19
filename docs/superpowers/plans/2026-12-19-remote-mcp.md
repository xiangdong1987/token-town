# 远程 MCP 与浏览器授权 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 玩家用一条 `claude mcp add --transport http town <P>/mcp` 加浏览器里点一次「允许」，就把自己的 AI 连进小镇，连接保持 30 天。

**Architecture:** town-server 新增 OAuth 2.1 授权服务（元数据、动态注册、授权码 + PKCE、刷新轮换、撤销）和 rmcp Streamable HTTP 的 `/mcp`。授权得到的连接就是 `agent_grants` 里 `kind='oauth'` 的一行，访问令牌沿用 `tt_` 格式，现有鉴权、列表、撤销全部复用。`/mcp` 的工具与本地 `town-mcp` 是同一份代码（抽到新 crate `town-tools`），每次调用用本次请求的 Bearer 回调本机 `/api/v1`。

**Tech Stack:** Rust 1.100、Axum 0.8、SQLx 0.9（PostgreSQL）、rmcp 3.16（`transport-streamable-http-server`）、Vue 3 + Vitest。

**Spec:** `docs/superpowers/specs/2026-12-19-remote-mcp-design.md`

## Global Constraints

- `<P>` = `TOWN_PUBLIC_URL`（去掉末尾 `/`）；`issuer` = `<P>`；资源 = `<P>/mcp`。不新增环境变量。
- 访问令牌：现有 `tt_` + 64 位十六进制，`expires_at = min(now + 24h, connection_expires_at)`。刷新令牌前缀 `ttr_` + 64 位十六进制。授权码前缀 `ttc_` + 64 位十六进制。三者库里只存 SHA-256 摘要（`auth::digest`），不进日志、错误信息。
- 连接有效期 30 天，从授权码换令牌时算起，不滑动。授权码 10 分钟、一次性。刷新宽限 60 秒。每位玩家同时有效的 oauth 连接最多 10 条。
- 动态注册：只收公共客户端（`token_endpoint_auth_method` 缺省或 `none`）；`redirect_uris` 1–5 个，每个是 `http://localhost|127.0.0.1|[::1]:<任意端口>/<路径>` 或 `https://…`，不得带 fragment；`client_name` 最多 64 字，缺省显示「未命名的 AI 客户端」。从未授权且注册超过 24 小时的客户端在下次注册时清理。
- 回环回调地址比较时忽略端口，协议、主机、路径必须一致；非回环必须完全一致。
- 范围：`propose` 包含 `read`。客户端请求含 `propose` 或未写范围 → 页面默认「读取 + 提案」；只请求 `read` → 默认「只读」；玩家可任选。`offline_access` 不影响授权，**总是发刷新令牌**；令牌响应 `scope` = 选中档 + ` offline_access`。
- OAuth 端点错误格式按 RFC 6749：`{error, error_description}`；令牌响应带 `Cache-Control: no-store`。
- 所有「撤销整条连接」（玩家撤销、重放、授权码重用、同客户端重新授权替换、`/oauth/revoke`）都在同一事务里把该凭据的 `pending` 提案改为 `revoked` 并在提交后 `proposals::notify`，与现有 `revoke_grant` 一致。
- `/mcp` 只认 Bearer：无 Authorization 头或令牌无效 → 401，头 `WWW-Authenticate: Bearer resource_metadata="<P>/.well-known/oauth-protected-resource/mcp"`；带 `Origin` 且不等于 `<P>` 的源 → 403；不回落 cookie。
- 服务器不得因本功能多出 `keyring` / `rpassword` / dbus 依赖。T10：对外 HTTP 只发给已配置的身份提供方，`/mcp` 的回调只发往本机回环地址。
- 迁移号 `0016_remote_mcp.sql`（main 上已有到 0015）。线上是先起新版再停旧版：只加表、加可空列、放宽或拆分约束，旧代码读写 `agent_grants` 不受影响。
- 面向玩家的文案用中文，不出现 `just`、「仓库根目录」。

## Review Focus

1. Claude Code 实际发来的 `redirect_uri` 是 `http://localhost:<随机端口>/callback`，注册时与授权时端口可能不同 → 必须放行（Task 2、3 有测试）。
2. 客户端没收到刷新响应后用旧刷新令牌重试（60 秒内）→ 照常换新，不能把玩家断开（Task 4 有测试）。
3. 生产域名经 nginx 转发到 `/mcp`，rmcp 默认的 Host 白名单会拒绝 `town.xfuteam.com` → 必须按 `<P>` 的主机放行（Task 5 有测试：Host 为 `<P>` 主机时 200）。
4. 授权页在未登录时被打开，GitHub 登录完要回到同一个授权页且参数不丢（Task 3 有测试）。
5. 恶意网站把授权页嵌进 iframe 或伪造 POST 替玩家点「允许」→ 页面头禁止嵌入，POST 只收 JSON 且只认会话（Task 3 有测试）。

---

### Task 1: 抽出共享的工具 crate `town-tools`，支持按请求取令牌

**Files:**
- Create: `crates/town-tools/Cargo.toml`、`crates/town-tools/src/lib.rs`
- Move: `crates/town-mcp/src/client.rs` → `crates/town-tools/src/client.rs`；`crates/town-mcp/src/tools.rs` → `crates/town-tools/src/tools.rs`；`token.rs` 中 `TokenSource`、`TokenError`、`StaticToken`、`normalize_server` → `crates/town-tools/src/token.rs`
- Modify: `Cargo.toml`（workspace members）、`crates/town-mcp/Cargo.toml`、`crates/town-mcp/src/{lib.rs,token.rs,main.rs}`、`crates/town-mcp/tests/mcp.rs`（只改 use 路径）
- Test: `crates/town-tools/src/tools.rs` 内单元测试

**Interfaces:**
- Produces（Task 5 用）：
  - `town_tools::client::TownClient::with_token(&self, token: Arc<dyn TokenSource>) -> TownClient`：共用同一个 `reqwest::Client` 与地址。
  - `town_tools::tools::TownTools::new(client: TownClient) -> TownTools`：固定令牌模式（stdio 用，行为不变）。
  - `town_tools::tools::TownTools::per_request(client: TownClient) -> TownTools`：每次工具调用从 `RequestContext` 的 `extensions` 里取 `http::request::Parts`，用其中的 Bearer 调用；取不到 → 工具结果为错误，code `NOT_LOGGED_IN`。
  - `town_tools::tools::bearer_from_parts(parts: &http::request::Parts) -> Option<String>`：只认恰好一个 `Authorization: Bearer <token>` 头。
  - `town_mcp` 继续 `pub use town_tools::{client, tools}`，并保留 `town_mcp::token::{KeyringToken, KEYRING_SERVICE}` 与重新导出的 `TokenSource`、`StaticToken`。
- `town-tools` 依赖：`reqwest`、`rmcp`（`server`、`macros`、`schemars`）、`rustls`、`serde`、`serde_json`、`http`；**不**依赖 `keyring`、`rpassword`、`tokio` 的 `io-std`。

- [ ] **Step 1: 写失败的测试**（`crates/town-tools/src/tools.rs` 的 tests 模块）

```rust
#[test]
fn bearer_from_parts_takes_exactly_one_bearer() {
    let parts = |hs: &[&str]| { let mut b = http::Request::builder(); for h in hs { b = b.header("authorization", *h); } b.body(()).unwrap().into_parts().0 };
    assert_eq!(bearer_from_parts(&parts(&["Bearer tt_abc"])), Some("tt_abc".into()));
    assert_eq!(bearer_from_parts(&parts(&["bearer tt_abc"])), Some("tt_abc".into()));
    assert_eq!(bearer_from_parts(&parts(&[])), None);
    assert_eq!(bearer_from_parts(&parts(&["Basic x"])), None);
    assert_eq!(bearer_from_parts(&parts(&["Bearer a", "Bearer b"])), None);
}
```

现有 `tools.rs`、`client.rs` 的单元测试随文件一起移过来。

- [ ] **Step 2: 跑测试确认失败**：`cargo test -p town-tools`，预期编译失败（crate 还不存在）。
- [ ] **Step 3: 建 crate、移动代码、加 `with_token`、`per_request`、`bearer_from_parts`。** 工具函数加 `ctx: RequestContext<RoleServer>` 参数，内部经一个 `fn client(&self, ctx: &RequestContext<RoleServer>) -> ClientResult<TownClient>` 取客户端。`get_info` 的 instructions、工具名与描述一字不改。
- [ ] **Step 4: 验证**：`cargo test -p town-tools -p town-mcp`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo tree -p town-tools | grep -E "keyring|rpassword"` 无输出。`just test-db` 中 `town-mcp` 的端到端测试仍通过。
- [ ] **Step 5: 提交** `refactor: 抽出 town-tools，工具支持按请求取令牌`

---

### Task 2: 迁移、`public_url`、元数据与动态注册

**Files:**
- Create: `crates/town-server/migrations/0016_remote_mcp.sql`、`crates/town-server/src/oauth.rs`、`crates/town-server/tests/oauth.rs`
- Modify: `crates/town-server/src/lib.rs`（`AppState`、`mod oauth`）、`crates/town-server/src/main.rs`、`crates/town-server/src/api.rs`（路由）、`crates/town-server/tests/common/mod.rs`

**Interfaces:**
- `AppState` 新增 `pub public_url: String`（`prepare` 默认 `"http://127.0.0.1:8080"`，`main` 设为 `base`）与 `pub self_url: Option<String>`（Task 5 用，`prepare` 默认 `None`）。
- 迁移内容按 spec §5.2：`oauth_clients`、`oauth_codes`、`agent_grants` 新列 `kind`、`oauth_client_id`、`refresh_token_hash`、`prev_refresh_token_hash`、`connection_expires_at`、`refresh_rotated_at`、`oauth_code_hash`（发出这条连接的授权码摘要，授权码重用时据此撤销）；去掉原 7 天 CHECK，换成：`kind='manual'` 时 `expires_at <= created_at + 7 days` 且四个 oauth 列为空；`kind='oauth'` 时 `oauth_client_id`、`refresh_token_hash`、`connection_expires_at` 非空、`connection_expires_at <= created_at + 30 days`、`expires_at <= connection_expires_at`。
- `pub(crate) fn is_loopback_redirect(uri: &str) -> bool`、`pub(crate) fn redirect_matches(registered: &str, requested: &str) -> bool`（Task 3 用）。
- 路由：`GET /.well-known/oauth-protected-resource`、`GET /.well-known/oauth-protected-resource/mcp`、`GET /.well-known/oauth-authorization-server`、`POST /oauth/register`。字段按 spec §5.1 原样。
- 测试辅助（`common`）：`pub async fn setup_public(public_url: &str) -> Env`；`pub async fn form(env: &Env, uri: &str, pairs: &[(&str, &str)]) -> Reply`（`application/x-www-form-urlencoded` POST）；`pub async fn register_client(env: &Env, redirect: &str) -> String`（返回 client_id）。

- [ ] **Step 1: 写失败的测试**（`tests/oauth.rs`，`#[ignore = NEEDS_DB]` 同现有约定）

```rust
#[tokio::test] #[ignore = "需要 PostgreSQL"]
async fn metadata_is_derived_from_public_url() {
    let env = setup_public("https://town.example.com").await;
    let pr = call(&env, Method::GET, "/.well-known/oauth-protected-resource/mcp", None, None).await;
    assert_eq!(pr.body["resource"], "https://town.example.com/mcp");
    assert_eq!(pr.body["authorization_servers"], json!(["https://town.example.com"]));
    let asm = call(&env, Method::GET, "/.well-known/oauth-authorization-server", None, None).await;
    assert_eq!(asm.body["issuer"], "https://town.example.com");
    assert_eq!(asm.body["token_endpoint"], "https://town.example.com/oauth/token");
    assert_eq!(asm.body["registration_endpoint"], "https://town.example.com/oauth/register");
    assert_eq!(asm.body["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(asm.body["token_endpoint_auth_methods_supported"], json!(["none"]));
    assert!(asm.body["scopes_supported"].as_array().unwrap().contains(&json!("offline_access")));
    assert_eq!(asm.body["authorization_response_iss_parameter_supported"], true);
    cleanup(env).await;
}

#[tokio::test] #[ignore = "需要 PostgreSQL"]
async fn register_accepts_loopback_any_port_and_https_only() {
    // 201 + client_id：["http://localhost:53682/callback"]、["http://127.0.0.1:1/cb"]、["http://[::1]:9/cb"]、["https://app.example/cb"]
    // 400 invalid_redirect_uri：["http://example.com/cb"]、["javascript:alert(1)"]、["https://a/cb#x"]、[]、6 个地址
    // 400 invalid_client_metadata：token_endpoint_auth_method = "client_secret_basic"
    // client_name 70 字 → 返回的 client_name 为前 64 字；缺省 → 「未命名的 AI 客户端」
}

#[tokio::test] #[ignore = "需要 PostgreSQL"]
async fn stale_unused_clients_are_cleaned_on_register() {
    // 注册 A；把 A 的 created_at 改成 25 小时前；再注册 B → A 不在 oauth_clients 里。
    // 另一个 last_authorized_at 非空且 25 小时前注册的客户端保留。
}

#[tokio::test] #[ignore = "需要 PostgreSQL"]
async fn grant_kind_constraints() {
    // 直接 INSERT：manual 行 expires_at = created_at + 8 天 → 失败；
    // oauth 行 connection_expires_at = created_at + 31 天 → 失败；oauth 行缺 refresh_token_hash → 失败。
    // 现有手动创建凭据接口仍然成功（kind 默认 manual）。
}
```

`redirect_matches` 的纯函数单元测试放在 `oauth.rs`：注册 `http://localhost:1234/callback` 对 `http://localhost:5678/callback` 为真；换路径、换主机（`127.0.0.1`）、`https` 对 `http` 都为假；`https://a/cb` 只匹配完全相同的串。

- [ ] **Step 2: 跑测试确认失败**：`just test-db`（或 `cargo test -p town-server --test oauth -- --include-ignored`），预期 404 / 编译失败。
- [ ] **Step 3: 实现** 迁移、`AppState` 字段、`oauth.rs` 中的元数据与注册处理函数、路由。`client_id` 用 32 字节随机十六进制。注册与清理在同一事务。
- [ ] **Step 4: 验证**：`just check`、`just test-db` 全绿（含 m4、m5a、admin 现有测试）。
- [ ] **Step 5: 提交** `feat(server): OAuth 元数据与动态注册`

---

### Task 3: 授权确认接口与 GitHub 登录回跳

**Files:**
- Modify: `crates/town-server/src/oauth.rs`、`crates/town-server/src/api.rs`、`crates/town-server/src/auth_github.rs`、`crates/town-server/src/lib.rs`（`/oauth/authorize` 页面头）、`crates/town-server/tests/oauth.rs`、`crates/town-server/tests/m5a.rs`

**Interfaces:**
- Consumes：Task 2 的 `redirect_matches`、`oauth_clients`、`oauth_codes`。
- `GET /api/v1/oauth/authorize?<OAuth 参数>`（`Session` 提取器；AI Bearer → 401 AGENT_NOT_ALLOWED）返回三种之一：
  - `400 {code: "OAUTH_CLIENT_INVALID", message}`：client 不存在或 redirect 不匹配。**不含任何跳转地址。**
  - `200 {redirect: "<redirect_uri>?error=invalid_request&error_description=…&state=…&iss=<P>"}`：其余参数错误（缺 `code_challenge`、方法不是 `S256`、`response_type` ≠ `code`、`resource` 既不是 `<P>/mcp` 也不是 `<P>`）。
  - `200 {clientName, redirectHost, defaultScope: "read"|"propose", nickname}`。
  - 未登录 → 现有 401 UNAUTHORIZED（参数校验先于登录检查做 client/redirect 那一步，以便错误页不依赖登录）。
- `POST /api/v1/oauth/authorize`（`Session`，只收 `application/json`，否则 415）：body `{params: {<同 GET 的参数>}, scope: "read"|"propose", decision: "allow"|"deny"}` → `200 {redirect}`。`allow` 时插入 `oauth_codes`（10 分钟），`redirect` = `redirect_uri?code=ttc_…&state=…&iss=<P>`；`deny` → `?error=access_denied&state=…&iss=<P>`。已有 10 条有效 oauth 连接且不是同客户端替换时 → `409 {code: "OAUTH_TOO_MANY"}`。
- `state` 原样带回（URL 编码）；没有 `state` 就不带。
- `/oauth/authorize` 的页面响应（SPA 的 index.html）加 `X-Frame-Options: DENY`、`Content-Security-Policy: frame-ancestors 'none'`、`Referrer-Policy: no-referrer`。
- GitHub：`GET /auth/github/start?intent=login&return_to=<站内路径>`。`return_to` 只接受以 `/oauth/authorize?` 开头、不含 `//`、不含 `\` 的串，存进 `town_oauth` cookie；登录成功后 302 到它，否则照旧。

- [ ] **Step 1: 写失败的测试**

```rust
// tests/oauth.rs
async fn authorize_rejects_unknown_client_without_redirect()       // 400 OAUTH_CLIENT_INVALID，body 里没有 "redirect"
async fn authorize_rejects_mismatched_redirect_without_redirect()   // 注册 localhost/callback，请求 localhost/other → 同上
async fn authorize_accepts_other_loopback_port()                    // 注册 :1234，请求 :5678 → 200 clientName
async fn authorize_param_errors_redirect_with_error()               // 缺 code_challenge、method=plain、response_type=token、resource=https://evil → redirect 含 error=invalid_request 与 iss=
async fn authorize_requires_browser_session()                       // 无 cookie → 401；Bearer tt_… → 401 AGENT_NOT_ALLOWED
async fn authorize_default_scope()                                   // scope 缺省、"propose offline_access" → defaultScope "propose"；"read" → "read"
async fn consent_allow_issues_code_and_deny_returns_access_denied() // redirect 以注册地址开头，含 code=ttc_、state 原样、iss=<P>；deny 含 error=access_denied；oauth_codes 只存摘要（表里查不到明文）
async fn consent_rejects_form_posts()                               // Content-Type application/x-www-form-urlencoded → 415
async fn consent_caps_connections_at_ten()                          // 预置 10 条有效 oauth 行（不同 client）→ 第 11 次 allow 返回 409 OAUTH_TOO_MANY；同一 client 再授权不受限
async fn authorize_page_forbids_framing()                           // 带 web_dir 启动，GET /oauth/authorize?x=1 → 头含 X-Frame-Options: DENY 与 frame-ancestors 'none'
// tests/m5a.rs
async fn github_login_returns_to_authorize_page()                   // start?intent=login&return_to=/oauth/authorize?client_id=a%26state=b → 回调后 Location 恰为 /oauth/authorize?client_id=a&state=b
async fn github_return_to_rejects_offsite()                         // return_to=https://evil、//evil、/island/1、/oauth/authorize?\\evil → 回调后跳转与不带 return_to 时相同
```

- [ ] **Step 2: 跑测试确认失败**：`just test-db`，新测试失败。
- [ ] **Step 3: 实现** 两个处理函数、页面头、`return_to`。参数结构体对 GET query 与 POST `params` 共用一个类型。
- [ ] **Step 4: 验证**：`just check`、`just test-db` 全绿。
- [ ] **Step 5: 提交** `feat(server): OAuth 授权确认与 GitHub 登录回跳`

---

### Task 4: 令牌端点、刷新轮换、撤销

**Files:**
- Modify: `crates/town-server/src/oauth.rs`、`crates/town-server/src/agent.rs`、`crates/town-server/src/api.rs`、`crates/town-server/tests/oauth.rs`

**Interfaces:**
- Consumes：Task 3 的 `oauth_codes` 行（`client_id`、`player_id`、`scope`、`redirect_uri`、`code_challenge`、`resource`）。
- `POST /oauth/token`（form）：
  - `grant_type=authorization_code`：参数 `code`、`redirect_uri`、`client_id`、`code_verifier`、`resource?`。成功 → 插入 `kind='oauth'` 行（`label` = 客户端名，截到现有 label 上限），同事务撤销同玩家同客户端的旧 oauth 连接，`oauth_clients.last_authorized_at = now()`。
  - `grant_type=refresh_token`：参数 `refresh_token`、`client_id`。规则按 spec §5.6，宽限 60 秒以 `refresh_rotated_at` 计。
  - 成功 `200 {access_token, token_type: "Bearer", expires_in, refresh_token, scope}`；失败 `400 {error: "invalid_grant"|"invalid_request"|"unsupported_grant_type"|"invalid_client"}`。
- `POST /oauth/revoke`（form `token`、`token_type_hint?`）：刷新令牌或 `tt_` 访问令牌都撤销整条连接；未知令牌也 200。
- `agent.rs`：抽出 `pub(crate) async fn revoke_connection(tx: &mut PgConnection, grant_id: i64) -> sqlx::Result<Vec<i64>>`（返回被作废的提案 id，调用方提交后 notify），`revoke_grant` 改用它。
- 凭据列表 JSON 增加 `kind` 与 `connectionExpiresAt`（manual 为 null）。

- [ ] **Step 1: 写失败的测试**（`tests/oauth.rs`；辅助 `async fn authorize(env, cookie, client_id, scope) -> (code, verifier)` 走 Task 3 的接口）

```rust
async fn code_exchange_yields_working_token()          // access_token 以 tt_ 开头，能调 GET /api/v1/me；refresh_token 以 ttr_ 开头；expires_in == 86400；scope == "propose offline_access"；Cache-Control: no-store
async fn code_exchange_rejects_bad_inputs()            // 错 verifier、换 redirect_uri、换 client_id、resource 与授权时不同、过期码（改 expires_at）→ invalid_grant
async fn reused_code_revokes_connection()              // 第二次用同一 code → invalid_grant，且第一次拿到的 access_token 调 /me 得 401
async fn refresh_rotates_tokens()                      // 刷新后旧 access_token 401、新的 200；grant id 不变；列表里仍只有一条
async fn refresh_within_grace_rotates_again()          // 刷新一次后立刻用旧 refresh 再刷 → 200，上一次发的新 access_token 401
async fn refresh_replay_after_grace_revokes()          // 刷新后把 refresh_rotated_at 改到 61 秒前，再用旧 refresh → invalid_grant；连接 revoked_at 非空；该凭据的 pending 提案变 revoked
async fn refresh_rejected_after_connection_expiry()    // 把 connection_expires_at 改到过去 → invalid_grant
async fn refresh_rejected_after_player_revokes()       // 网页撤销后刷新 → invalid_grant
async fn refresh_rejected_for_other_client()           // 另一 client_id → invalid_grant
async fn access_token_never_outlives_connection()      // connection_expires_at 改到 1 小时后再刷新 → expires_in <= 3600
async fn reauthorize_same_client_replaces_old()        // 同客户端第二次换码后，第一条 revoked；列表有效 oauth 行只有一条
async fn revoke_endpoint_kills_connection()            // 用 refresh 撤销 → 访问 401、刷新 invalid_grant；用 tt_ 撤销同样；乱写的 token → 200
async fn grants_list_shows_oauth_connection()          // GET 凭据列表含 kind "oauth"、connectionExpiresAt、label 为客户端名
async fn read_scope_token_cannot_propose()             // 选 read 授权得到的令牌 POST 提案 → 401 AGENT_NOT_ALLOWED（与现有 read 凭据相同）
```

- [ ] **Step 2: 跑测试确认失败**：`just test-db`。
- [ ] **Step 3: 实现**。换码用 `UPDATE oauth_codes SET used_at = now() WHERE code_hash = $1 AND used_at IS NULL AND expires_at > now() RETURNING …` 保证一次性；已用过的码再来时按 `code_hash` 找到其发出的连接并撤销（用 Task 2 迁移里的 `agent_grants.oauth_code_hash`）。刷新用 `SELECT … FOR UPDATE` 锁行再轮换。
- [ ] **Step 4: 验证**：`just check`、`just test-db` 全绿。
- [ ] **Step 5: 提交** `feat(server): OAuth 令牌、刷新轮换与撤销`

---

### Task 5: `/mcp` 远程端点

**Files:**
- Create: `crates/town-server/src/mcp.rs`、`crates/town-server/tests/remote_mcp.rs`
- Modify: `crates/town-server/Cargo.toml`（依赖 `town-tools`、`rmcp` 加 `transport-streamable-http-server`）、`crates/town-server/src/lib.rs`、`crates/town-server/src/main.rs`、`crates/town-server/src/api.rs`

**Interfaces:**
- Consumes：Task 1 的 `TownTools::per_request`、`TownClient`；Task 2 的 `public_url`、`self_url`；Task 4 的令牌。
- `main`：绑定 listener 后 `state.self_url = Some(format!("http://127.0.0.1:{}", listener.local_addr()?.port()))`。`self_url` 为 `None` 时 `/mcp` 返回 503（只在测试里没启动 listener 时出现）。
- `/mcp` 路由（POST、GET、DELETE）外层先做：Origin 检查 → Bearer 存在且 `current_caller(allow_agent=true)` 通过（只做鉴权，不改语义）→ 交给 `StreamableHttpService`：`legacy_session_mode = false`、`json_response = true`、`allowed_hosts` 放 `<P>` 的主机（含端口时带端口）和 `127.0.0.1`、`localhost`。
- 401 响应体 `{error: "invalid_token"}`，带 Global Constraints 里的 `WWW-Authenticate`。

- [ ] **Step 1: 写失败的测试**（`tests/remote_mcp.rs`：同 `town-mcp/tests/mcp.rs` 的做法，在 127.0.0.1 随机端口真实启动 town-server，`public_url` 设为 `http://127.0.0.1:<port>`，`self_url` 同；用 rmcp 的 Streamable HTTP 客户端连 `/mcp`，令牌通过 Task 4 的流程拿到）

```rust
async fn mcp_without_token_is_401_with_resource_metadata()  // 无头 → 401，WWW-Authenticate 含 resource_metadata="http://127.0.0.1:<port>/.well-known/oauth-protected-resource/mcp"
async fn mcp_ignores_session_cookie()                       // 只带会话 cookie → 401
async fn mcp_rejects_foreign_origin()                       // Origin: https://evil.example → 403；Origin 等于 public_url → 通过
async fn mcp_accepts_public_host()                          // public_url = https://town.example.com，请求 Host: town.example.com → 不是 403/421
async fn mcp_tools_match_local_and_work()                   // list_tools 的名字集合与 town-mcp 相同且不含 confirm/reject；get_me 返回昵称；propose_actions 返回 pending 提案；网页确认后 get_proposal 显示 confirmed
async fn mcp_read_token_cannot_propose()                    // read 范围令牌调 propose_actions → 工具错误 code AGENT_NOT_ALLOWED
async fn mcp_revoked_token_is_401()                         // 网页撤销后再调 → 401
```

- [ ] **Step 2: 跑测试确认失败**：`just test-db`。
- [ ] **Step 3: 实现** `mcp.rs` 与接线；`town-tools` 的 `TownClient` 指向 `self_url`。
- [ ] **Step 4: 验证**：`just check`、`just test-db` 全绿；`cargo tree -p town-server | grep -E "keyring|rpassword"` 无输出；`docker build .` 成功（可选，本地有 docker 时）。
- [ ] **Step 5: 提交** `feat(server): 远程 MCP 端点 /mcp`

---

### Task 6: 网页授权页、「连接 AI」面板与文档

**Files:**
- Create: `apps/web/src/oauth.ts`、`apps/web/src/oauth.test.ts`、`apps/web/src/components/OAuthAuthorizeView.vue`
- Modify: `apps/web/src/App.vue`（`/oauth/authorize` 视图）、`apps/web/src/components/AgentPanel.vue`、`apps/web/src/api.ts`、`docs/connect-ai.md`、`docs/deploy.md`（一句：整站转发即可，`/mcp`、`/oauth/*`、`/.well-known/*` 无需额外配置）、`docs/technical-design.md`（T06 加「远程 MCP 同样不能确认」）、`README.md`（如有连接 AI 的说明则同步）

**Interfaces:**
- Consumes：Task 3 的 GET/POST `/api/v1/oauth/authorize`、Task 4 的凭据 `kind`、`connectionExpiresAt`。
- `oauth.ts` 纯函数：
  - `authorizeQuery(search: string): string`：原样保留 OAuth 参数（`response_type`、`client_id`、`redirect_uri`、`code_challenge`、`code_challenge_method`、`state`、`scope`、`resource`），丢掉其他。
  - `githubReturnTo(pathname: string, search: string): string`：`/auth/github/start?intent=login&return_to=<encodeURIComponent(pathname + search)>`。
  - `mcpCommand(origin: string): string`：`claude mcp add --transport http town ${origin}/mcp`。
  - `grantKindLabel(kind: 'manual'|'oauth'): string`：`oauth` → 「授权连接」，`manual` → 「手动凭据」。
- 授权页三态：错误（显示服务器 message，不跳转）、未登录（GitHub 已启用 → 「用 GitHub 登录」按钮，链接为 `githubReturnTo(...)`；未启用 → 「请用你平时玩的浏览器打开这个页面，或找运营要登录链接」）、可同意（文案见 spec §5.4 第 3 条，两档单选，「允许」「拒绝」）。收到 `{redirect}` 后 `location.assign(redirect)`。409 OAUTH_TOO_MANY 显示「授权连接太多，先在『连接 AI』里撤销一些」。
- 面板布局按 spec §5.8：命令与地址各带复制按钮；「我的凭据」oauth 行显示「授权连接 · 到期 MM-DD」；手动创建表单与本地 `town-mcp` 步骤折进「高级」（`<details>`），步骤里不出现 `just`，改为指向 `docs/connect-ai.md`。

- [ ] **Step 1: 写失败的测试**（`oauth.test.ts`）

```ts
it('authorizeQuery keeps only OAuth params', () => {
  expect(authorizeQuery('?client_id=a&redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcb&state=s%26x&evil=1'))
    .toBe('client_id=a&redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcb&state=s%26x')
})
it('githubReturnTo encodes the whole authorize url', () => {
  expect(githubReturnTo('/oauth/authorize', '?client_id=a&state=b'))
    .toBe('/auth/github/start?intent=login&return_to=%2Foauth%2Fauthorize%3Fclient_id%3Da%26state%3Db')
})
it('mcpCommand uses the site origin', () => {
  expect(mcpCommand('https://town.xfuteam.com')).toBe('claude mcp add --transport http town https://town.xfuteam.com/mcp')
})
it('grantKindLabel', () => { expect(grantKindLabel('oauth')).toBe('授权连接'); expect(grantKindLabel('manual')).toBe('手动凭据') })
```

- [ ] **Step 2: 跑测试确认失败**：`cd apps/web && npx vitest run src/oauth.test.ts`。
- [ ] **Step 3: 实现** `oauth.ts`、视图、面板、文档。`docs/connect-ai.md` 以远程连接为第一节（Claude Code 命令 + `/mcp` 授权 + 其他客户端填地址 + 撤销），原本地 `town-mcp` 内容移到「高级：本地 town-mcp」。
- [ ] **Step 4: 验证**：`just check`（含前端 lint、类型检查、Vitest、构建）全绿。用浏览器打开 `/oauth/authorize?...` 三种状态各看一次，375px 宽下不溢出。
- [ ] **Step 5: 提交** `feat(web): OAuth 授权页与「连接 AI」面板改版`

---

### 验收（实现完成后，由主会话执行）

1. 本地起 `town-m5a` 预览（8081，`TOWN_PUBLIC_URL=http://127.0.0.1:8081`），真实 Claude Code：`claude mcp add --transport http town-local http://127.0.0.1:8081/mcp`，`/mcp` 授权，调 `get_me`，提交提案并在网页确认。
2. 网页撤销后 Claude Code 再调失败并提示重新授权；验收后 `claude mcp remove town-local`。
3. 生产上线后由用户在 `https://town.xfuteam.com/mcp` 再走一遍。
