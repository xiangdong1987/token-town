# M5a GitHub 登录、绑定与找回 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 玩家能绑定 GitHub 并用它在任何浏览器找回自己的岛；邀请入驻可同时绑定；运营可发一次性登录链接；未配置 GitHub 的服务器隐藏全部入口。

**Architecture:** town-server 新增 `external_identities` 与 `login_links` 两表、`auth_github` 模块（OAuth 网页流程，state 存短期 cookie）、`login_links` 模块与 CLI 子命令；对 GitHub 的 HTTP 调用走一个可配置基址的 reqwest 客户端（ring TLS），测试用本地假 GitHub。网页加入口、账号面板和 `/login` 页。

**Tech Stack:** Rust 1.100 / Axum 0.8 / SQLx 0.9 / PostgreSQL；reqwest 0.13（`rustls-no-provider` + rustls `ring`，与 town-mcp 相同）；Vue 3 + Vitest。

**Spec:** `docs/superpowers/specs/2026-12-19-m5a-github-account-design.md`（上位：`docs/superpowers/specs/2026-12-19-co-creation-design.md`）

## Global Constraints

- 一个 GitHub 账号（按数字 id `subject`）只对应一个玩家；一个玩家只绑一个 GitHub：库表唯一约束 (`provider`,`subject`) 与 (`player_id`,`provider`)。冲突错误码 `GITHUB_ALREADY_BOUND` / `PLAYER_ALREADY_BOUND`，冲突时不改任何数据。
- GitHub 未配置（`TOWN_GITHUB_CLIENT_ID` 或 `TOWN_GITHUB_CLIENT_SECRET` 缺失）时：`GET /api/v1/auth/providers` 返回 `{"github": false}`，`/auth/github/*` 返回 404，网页不显示任何 GitHub 入口。
- 回调地址 = `<TOWN_PUBLIC_URL>/auth/github/callback`；`TOWN_GITHUB_OAUTH_BASE` 默认 `https://github.com`，`TOWN_GITHUB_API_BASE` 默认 `https://api.github.com`。
- OAuth state：随机 32 字节，cookie `town_oauth` 只存摘要 + 意图 + 入驻信息，HttpOnly、SameSite=Lax、Path=`/auth/github`、Max-Age 600；回调里无论成败都删除；只能用一次。
- 不申请任何 GitHub scope；GitHub 访问令牌、授权码、客户端秘钥、登录链接令牌不得进入日志、库表明文、错误信息或 Debug 输出。
- 对 GitHub 的请求：超时 10 秒，不跟随重定向，只访问上述两个基址；服务器仍不调用任何 AI 模型。
- 回调后的跳转只能是本站固定路径：`/island/<自己的岛>`、`/`、`/join?code=…`，结果以查询参数 `auth=<结果码>` 传给网页显示提示。
- 会话 cookie 与现有入驻完全一致（复用 `auth::session_cookie`，30 天）。
- 一次性登录链接：`town-server login-link <玩家 id>` 打印 `<TOWN_PUBLIC_URL>/login?token=<64 hex>`；只存 SHA-256；15 分钟过期；用一次作废；`POST /api/v1/login-links/redeem {"token"}` 成功签发会话，失败统一 `LOGIN_LINK_INVALID`（401），不区分过期 / 已用 / 不存在。
- `GET /api/v1/me` 增加 `github: {"login": string} | null`。
- 第一阶段邀请制：没有邀请码不能用 GitHub 创建新玩家。
- 迁移文件 `0008_accounts.sql`；DB 测试放 `crates/town-server/tests/m5a.rs`，`#[ignore = "需要 PostgreSQL"]`，`just test-db` 运行。
- 所有用户可见文字中文；网页 12/24px 像素字体与暖木牌样式；窄屏 375px 可用。

## Review Focus

1. **state 重放与跨意图**：同一 state 第二次回调、或把 `bind` 的 state 用在别的会话 → 一律失败、不改数据。
2. **join 中途失败**：GitHub 已被别人绑定时邀请码不能被消耗、不能留下半个玩家或岛（同一事务）。
3. **bind 时会话被换**：发起 bind 后换了登录玩家再回调 → 按回调时的会话为准还是拒绝？规定：state cookie 记录发起者 player_id，回调时会话玩家必须一致，否则 `AUTH_STATE_INVALID`。
4. **秘钥泄露**：错误链路（换令牌失败、GitHub 返回非 JSON）打印的错误不得含 code / token / client secret。
5. **未配置 GitHub 的社区服**：网页和接口都不暴露入口，且现有入驻、登录不受影响。

---

### Task 1: 账号数据、一次性登录链接与 providers 接口

**Files:**
- Create: `crates/town-server/migrations/0008_accounts.sql`, `crates/town-server/src/accounts.rs`, `crates/town-server/tests/m5a.rs`
- Modify: `crates/town-server/src/{lib.rs,api.rs,main.rs,auth.rs}`

**Interfaces:**
- Produces: `GithubConfig { client_id, client_secret, oauth_base, api_base, callback_url }`（`Option<GithubConfig>` 放进 `AppState.github`，由 main 从环境变量构造；`Debug` 必须隐藏 secret）；`accounts::create_login_link(pool, player_id) -> String`；`accounts::bind(tx, player_id, provider, subject, login) -> ApiResult<()>`（冲突返回上面的错误码）；`accounts::find_player(pool, provider, subject) -> Option<i64>`；`auth::issue_session(pool, player_id) -> Cookie`（从现有入驻代码抽出，入驻改为调用它）。

- [ ] 写失败的 DB 测试：providers 未配置返回 false；`/me` 的 `github` 为 null；login-link 成功换到会话并能 `GET /me`；同一链接第二次 401 `LOGIN_LINK_INVALID`；过期（SQL 改 expires_at）401；伪造 401；`accounts::bind` 两种冲突各返回对应码且不改数据。
- [ ] 迁移、模块、路由、CLI 子命令 `login-link <id>`（玩家不存在时报错退出码 1）。
- [ ] `just check`、`just test-db` 通过；提交 `feat(server): 账号绑定表与运营一次性登录链接`。

### Task 2: GitHub OAuth 网页流程

**Files:**
- Create: `crates/town-server/src/auth_github.rs`
- Modify: `crates/town-server/Cargo.toml`（reqwest、rustls ring，与 town-mcp 同版本同特性）, `src/{lib.rs,api.rs}`, `tests/m5a.rs`（及 `tests/common/mod.rs` 的假 GitHub）

**Interfaces:**
- Consumes: Task 1 的 `GithubConfig`、`accounts::*`、`auth::issue_session`、现有入驻函数（抽出可在事务内调用的版本）。
- Produces: `GET /auth/github/start?intent=login|bind|join[&code&nickname]`、`GET /auth/github/callback?code&state`；结果码 `auth=` 取值：`github_login_ok`、`github_not_bound`、`github_bind_ok`、`GITHUB_ALREADY_BOUND`、`PLAYER_ALREADY_BOUND`、`github_join_ok`、`AUTH_STATE_INVALID`、`GITHUB_FAILED`、以及入驻原有错误码（邀请码无效、昵称无效）。

- [ ] 测试里起一个假 GitHub（axum，127.0.0.1:0）：`POST /login/oauth/access_token` 按 code 返回令牌或错误，`GET /user` 按令牌返回 `{id, login}`；可配置为失败。
- [ ] 写失败测试覆盖 Review Focus 1–3 及：login 成功（跳转到自己的岛、带会话 cookie）、未绑定、bind 成功、两种冲突、join 成功（玩家、岛、绑定都在）、join 时 GitHub 已被绑定 → 邀请码仍可再用、state 缺失 / 不符 / 过期、GitHub 换令牌失败 → `GITHUB_FAILED`；`start` 的 302 地址含 client_id、redirect_uri、state 且无 scope；未配置时两路由 404。
- [ ] 实现；HTTP 客户端 `redirect::Policy::none()`、10 秒超时、错误用 `without_url()`。
- [ ] `cargo tree -p town-server` 确认无 aws-lc / openssl；`just check`、`just test-db` 通过；提交 `feat(server): GitHub 登录、绑定与入驻`。

### Task 3: 网页入口、账号面板与 /login 页

**Files:**
- Create: `apps/web/src/components/AccountPanel.vue`, `apps/web/src/components/LoginLinkView.vue`, `apps/web/src/auth.ts`（+ `auth.test.ts`）
- Modify: `apps/web/src/{api.ts,App.vue}`, `apps/web/src/components/{JoinView.vue,IslandView.vue}`

**Interfaces:**
- Consumes: Task 1/2 的接口与 `auth=` 结果码。
- Produces: `authMessage(code: string): string`（结果码 → 中文提示，未知码给通用提示）。

- [ ] Vitest：`authMessage` 覆盖全部结果码；`/login` 读到 token 后立即 `history.replaceState` 抹掉。
- [ ] 首页（未登录且 providers.github）显示「用 GitHub 登录」（链接到 `/auth/github/start?intent=login`）；入驻页加「用 GitHub 入驻」（带上邀请码与昵称）；岛上「账号」面板：昵称、GitHub 状态或「绑定 GitHub」、退出登录；`auth=` 提示条显示后从地址栏移除该参数。
- [ ] `/login` 页调用 redeem，成功跳到自己的岛，失败显示原因与「请联系运营重新发链接」。
- [ ] `just check` 通过；提交 `feat(web): GitHub 登录入口、账号面板与登录链接页`。

### Task 4: 文档

- [ ] README 当前阶段改为 M5a，路线表把 M5 拆成 M5a / M5b 并按共建方案更新后续阶段；`docs/technical-design.md` 记录 `external_identities`、`login_links` 与「服务器对外请求仅限身份提供方」；新建 `docs/github-login.md`：注册 OAuth App、环境变量、自建服不启用时的表现、运营找回命令。
- [ ] 提交 `docs: M5a 账号与 GitHub 登录说明`。
