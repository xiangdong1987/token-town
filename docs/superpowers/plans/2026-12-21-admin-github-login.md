# 运营后台 GitHub 登录 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal：** 运营可以用绑定过的 GitHub 账号加验证码登录 `/admin/`，密码登录保留。

**Architecture：** 复用玩家的 GitHub OAuth，`auth_github.rs` 里多一种意图 `admin`。回调只签发一张 5 分钟的一次性登录票，后台新接口 `POST /admin/v1/login/github` 收验证码，换成正式会话。绑定走命令行，存 GitHub 数字 ID。

**Tech Stack：** Rust（axum、sqlx、PostgreSQL）、Vue 3（apps/admin）。

**Spec：** `docs/superpowers/specs/2026-12-21-admin-github-login-design.md`

## Global Constraints

- 迁移编号 `0023`，只加可空列和新表（start-first 滚动更新）。
- 票据 cookie：`town_admin_ticket`，Path=/admin，HttpOnly，Secure，SameSite=Strict，有效 300 秒。库里只存摘要（`auth::digest`）。
- 回跳地址固定：`/admin/?auth=github_totp`、`/admin/?auth=ADMIN_GITHUB_NOT_LINKED`，失败时 `/admin/?auth=<现有结果码>`。
- 验证码的失败计数和锁定（5 次、15 分钟）与密码登录共用。成功后签发的会话与密码登录完全相同。
- 后台身份仍只认 `town_admin`。玩家的 GitHub 绑定（`external_identities`）不参与后台。
- 不打印、不记录 GitHub 令牌和授权码。

## Review Focus

1. 被停用的运营账号用 GitHub 回调：必须走 `ADMIN_GITHUB_NOT_LINKED`，不能发票据。（Task 2 测试）
2. 同一张票据成功用过一次后再用：401 `ADMIN_GITHUB_TICKET_INVALID`。（Task 2 测试）
3. 票据过了 5 分钟：401 `ADMIN_GITHUB_TICKET_INVALID`。（Task 2 测试，直接改库里的 expires_at）
4. 账号已锁定时用 GitHub 票据加正确验证码：429 `ADMIN_LOCKED`。（Task 2 测试）
5. 把同一个 GitHub 绑给第二个运营账号：命令报错，不改数据。（Task 1 测试）

---

### Task 1：迁移、绑定函数与命令行

**Files:**
- Create: `crates/town-server/migrations/0023_admin_github.sql`
- Modify: `crates/town-server/src/admin/auth.rs`、`admin/mod.rs`（re-export）、`src/auth_github.rs`（公开 `lookup_user`）、`src/main.rs`（命令）
- Modify: `crates/town-server/tests/common/mod.rs`（假 GitHub 加 `GET /users/{login}`）
- Test: `crates/town-server/tests/admin_github.rs`

**Interfaces:**
- Produces:
  - `admin::link_github(pool, username: &str, github_id: i64, login: &str) -> Result<(), AccountError>`
  - `admin::unlink_github(pool, username) -> Result<(), AccountError>`
  - `AccountError::GithubTaken`，提示文字为「这个 GitHub 账号已绑定其他运营账号」
  - `auth_github::lookup_user(api_base: &str, login: &str) -> Result<(i64, String), String>`：不带令牌请求 `GET {api_base}/users/{login}`，返回 404 时报「GitHub 上没有这个用户」
- 迁移：`admin_users` 加 `github_id BIGINT UNIQUE`、`github_login TEXT`；新表 `admin_login_tickets (id BIGSERIAL PK, admin_id BIGINT NOT NULL REFERENCES admin_users(id), token_hash BYTEA NOT NULL UNIQUE, expires_at TIMESTAMPTZ NOT NULL, used_at TIMESTAMPTZ, created_at TIMESTAMPTZ NOT NULL DEFAULT now())`

- [ ] 测试 `link_github_binds_by_id_and_rejects_duplicates`：绑定 ops → 库里 github_id=42；再把 42 绑给 ops2 → `GithubTaken`，ops2 仍为 NULL；绑不存在的账号 → `NotFound`；unlink 后为 NULL。
- [ ] 测试 `lookup_user_reads_public_profile`：假 GitHub 登记 `octo`=42 → 返回 (42, "octo")；未知用户返回 Err。
- [ ] 实现上面这些。GitHub 用户名在请求前检查：1–39 位，只能是字母、数字和 `-`。
- [ ] `main.rs` 加两条命令 `admin link-github <用户名> <GitHub 用户名>` 和 `admin unlink-github <用户名>`，同时更新 `ADMIN_USAGE` 和文件头说明。`api_base` 取 `TOWN_GITHUB_API_BASE`，默认 `https://api.github.com`。成功时打印「已把运营账号 ops 绑到 GitHub @octo（ID 42）」。
- [ ] 运行 `cargo test -p town-server --test admin_github -- --include-ignored`，通过后提交。

### Task 2：回调的 admin 意图、登录票据与验证码接口

**Files:**
- Modify: `src/auth_github.rs`（`Intent::Admin`，home 为 `/admin/`，新加 `admin_login`）
- Modify: `src/admin/auth.rs`（票据签发与兑换，抽出公共的验证码与会话段）
- Modify: `src/admin/mod.rs`（路由 `POST /admin/v1/login/github`、`GET /admin/v1/login/methods`）
- Test: `tests/admin_github.rs`，以及 `auth_github.rs` 的单元测试

**Interfaces:**
- Produces:
  - `admin::auth::issue_ticket(pool, github_id: i64, login: &str) -> sqlx::Result<Option<Cookie<'static>>>`：只认未停用的账号，顺带刷新 `github_login`。
  - `admin::auth::login_github_at(pool, jar: &CookieJar, code: &str, now: u64) -> ApiResult<(Admin, Cookie<'static>)>`
  - `const TICKET_COOKIE: &str = "town_admin_ticket"`
  - 内部函数 `finish_totp(tx, id, role, username, secret, last_step, code, now)`：`login_at` 和 `login_github_at` 共用，负责校验验证码、记录失败或清零、签发会话。
  - 前端用的接口：`GET /admin/v1/login/methods` → `{"github": bool}`；`POST /admin/v1/login/github {code}` → 与 `/login` 相同的 JSON，并下发删除票据的 cookie。

- [ ] 单元测试：`Intent::Admin` 能经 cookie 编码解码还原；admin 意图带 player、code 或 return_to 时解码为 None；票据 cookie 的属性符合 Global Constraints。
- [ ] 集成测试 `github_admin_login_needs_link_and_totp`：
  - 未绑定的 GitHub 回调 → Location `/admin/?auth=ADMIN_GITHUB_NOT_LINKED`，不下发票据。
  - 绑定后回调 → `/admin/?auth=github_totp`，并下发票据。
  - 错误验证码 → 401 `ADMIN_LOGIN_FAILED`；正确验证码 → 200 并下发 `town_admin`；`/admin/v1/me` 返回 ops。
  - 同一张票据再用 → 401 `ADMIN_GITHUB_TICKET_INVALID`。
  - 没有票据 → 401 `ADMIN_GITHUB_TICKET_INVALID`。
  - 玩家用同一个 GitHub 登录游戏后，拿不到后台权限。
- [ ] 集成测试 `github_admin_ticket_expires_disabled_and_locked`：把 expires_at 改到过去 → 票据失效；disable 后回调 → NOT_LINKED；锁定状态下用正确验证码 → 429。
- [ ] 集成测试 `login_methods_reports_github`：配置了 GitHub 时为 true，没配置时为 false。
- [ ] 实现。原有 `admin_login_requires_second_factor_and_locks_out` 必须照旧通过。
- [ ] 运行 `cargo test -p town-server -- --include-ignored admin`，然后 `just check`，通过后提交。

### Task 3：登录页

**Files:**
- Modify: `apps/admin/src/api.ts`（`loginMethods()`、`loginGithub(code)`）
- Modify: `apps/admin/src/views/LoginView.vue`
- Test: `apps/admin/src/` 下现有的 vitest 写法，加一个 `authNotice(code)` 纯函数的测试

- [ ] 测试 `authNotice` 对以下结果码返回的提示文字：
  - `ADMIN_GITHUB_NOT_LINKED` →「这个 GitHub 账号没有绑定运营账号」
  - `AUTH_STATE_INVALID` →「GitHub 登录已过期，请重新点一次」
  - `GITHUB_FAILED` →「GitHub 授权没有完成」
  - 其他结果码返回 null。
- [ ] 实现登录页：
  - 读取 URL 里的 `auth` 参数后，用 `history.replaceState` 把它从地址栏去掉。
  - 是 `github_totp` 时，只显示验证码框，加一个「改用密码登录」链接；提交走 `loginGithub`。如果返回 `ADMIN_GITHUB_TICKET_INVALID`，回到普通表单并显示提示。
  - 否则显示原来的表单。`loginMethods().github` 为 true 时，在表单下方加一个「用 GitHub 登录」链接，指向 `/auth/github/start?intent=admin`。
- [ ] 运行 `just check`，通过后提交。
