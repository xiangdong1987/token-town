# GitHub 开放注册 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal：** 打开开关后，没有邀请码的人也能用 GitHub 账号入驻，但受 GitHub 账号年龄和每日名额两道限制。

**Architecture：** `auth_github.rs` 加一种新意图 `signup`，入驻的后半段与 `join` 共用（建玩家、绑定、settle、会话）。开关和两个限制值放在 `AppState.open_signup`，由 `main` 从环境变量读入。名额计数在事务里用咨询锁串行化。

**Tech Stack：** Rust（axum、sqlx）、Vue 3（apps/web）。

**Spec：** `docs/superpowers/specs/2026-12-22-github-open-signup-design.md`

## Global Constraints

- 环境变量：`TOWN_OPEN_SIGNUP=1` 才开放；`TOWN_SIGNUP_DAILY_LIMIT` 默认 20；`TOWN_SIGNUP_MIN_GITHUB_DAYS` 默认 30。没配 GitHub 时一律视为关闭。
- 结果码：`GITHUB_TOO_NEW`、`SIGNUP_FULL`、`SIGNUP_CLOSED`。成功沿用 `github_join_ok`，已绑定的 GitHub 沿用 `github_login_ok`。
- 迁移 `0024_open_signup.sql`，只加新表。
- 名额按 UTC 自然日计算，只统计 `open_signups` 表，邀请码入驻不计入。
- 任一步失败整体回滚：不能留下玩家、绑定或名额记录。

## Review Focus

1. 同时有两个请求争最后一个名额：只能成功一个（由咨询锁保证，测试改为顺序地把名额用满）。（Task 1）
2. GitHub 返回的 `created_at` 缺失或格式不对：按 `GITHUB_TOO_NEW` 处理，不能是 500。（Task 1 测试）
3. 已入驻过的 GitHub 走 `signup`：直接登录，不新建玩家、不占名额。（Task 1 测试）
4. 开关关闭时走 `signup`：发起时就回 `SIGNUP_CLOSED`，不跳 GitHub。（Task 1 测试）
5. 昵称不合法：发起时就带错误码跳回，不跳 GitHub。（Task 1 测试）

---

### Task 1：服务端

**Files:**
- Create: `crates/town-server/migrations/0024_open_signup.sql`，表 `open_signups (player_id BIGINT PRIMARY KEY REFERENCES players(id), github_id BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now())`，以及 `created_at` 上的索引。
- Modify: `src/lib.rs`（`AppState.open_signup: Option<OpenSignup>`，`pub struct OpenSignup { pub daily_limit: i64, pub min_github_days: i64 }`，加 `OpenSignup::from_lookup`）、`src/main.rs`、`src/auth.rs`（抽出 `create_player_in`）、`src/auth_github.rs`、`src/api.rs`（providers 增加 `openSignup`）
- Modify: `tests/common/mod.rs`：假 GitHub 的 `/user` 返回 `created_at`，默认 `2015-01-01T00:00:00Z`；加 `fn created_at(&self, login, value: Option<&str>)`；加 `setup_signup(gh, OpenSignup)`。
- Test: `tests/open_signup.rs`，以及 `lib.rs` 里 `from_lookup` 的单元测试

- [ ] 单元测试 `open_signup_from_env`：
  - 没有 `TOWN_OPEN_SIGNUP` 或不是 `1` → None；
  - 是 `1` → `{20, 30}`；
  - 两个限制值可以覆盖；
  - 值不合法时回到默认值。
- [ ] 集成测试 `signup_creates_player_and_counts_quota`：
  - 发起 `intent=signup&nickname=阿木` → 回调 → `/island/<id>?auth=github_join_ok`，玩家、绑定、`open_signups` 各 1 行；
  - 同一个 GitHub 再走一次 → `github_login_ok`，不新增任何行。
- [ ] 集成测试 `signup_rejects_new_accounts_and_full_days`：
  - `created_at` 设为 3 天前 → `/?auth=GITHUB_TOO_NEW`；
  - `created_at` 缺失 → `/?auth=GITHUB_TOO_NEW`；
  - `daily_limit=1` 时第二个 GitHub → `/?auth=SIGNUP_FULL`，且没有多出玩家；
  - 被拒的都不留任何行。
- [ ] 集成测试 `signup_closed_or_bad_nickname_never_reaches_github`：
  - 关闭时发起 → `/?auth=SIGNUP_CLOSED`，Location 不是 GitHub；
  - 昵称为空 → 跳回 `/?auth=<码>`；
  - providers 的 `openSignup` 开启时为 true、关闭时为 false。
- [ ] 实现：`Intent::Signup`（cookie 里只有昵称，不带 player、code 和 return_to）。`created_at` 先在 Rust 里用 `^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$` 检查格式，再在 SQL 里和 `now() - make_interval(days => $n)` 比较。名额检查前执行 `pg_advisory_xact_lock(hashtext('town_open_signup'))`。
- [ ] 运行 `cargo test -p town-server --lib`，确认 `cargo test --no-run` 能编译，再跑 `just check`，通过后提交。

### Task 2：首页入口与提示

**Files:**
- Modify: `apps/web/src/components/GuestView.vue`、`apps/web/src/auth.ts`、`apps/web/src/locales/auth.ts`、`apps/web/src/locales/world.ts`，以及读取 providers 的地方
- Test: `apps/web/src/auth.test.ts`

- [ ] 测试：`AUTH_CODES` 包含三个新结果码，`authMessage` 对每个新结果码都给出中文和英文提示（照现有测试的写法）。
- [ ] 实现：
  - providers 里 `openSignup` 为 true 时，在「我有邀请码」旁边加一个「用 GitHub 入驻」按钮，点开后出现昵称框。
  - 提交时跳到 `/auth/github/start?intent=signup&nickname=<encodeURIComponent>`。
  - 中文提示：
    - `GITHUB_TOO_NEW`：「这个 GitHub 账号注册不满 30 天，暂时不能入驻」
    - `SIGNUP_FULL`：「今天的入驻名额已满，明天再来」
    - `SIGNUP_CLOSED`：「现在没有开放注册，需要邀请码」
  - 英文提示同义。
- [ ] 运行 `just check`，用假后端在浏览器里看一眼首页，通过后提交。

### Task 3：文档

- [ ] 在 `docs/deploy.md` 的 GitHub 登录配置附近加「开放注册」一节，写清三个环境变量、默认值，以及邀请码入驻照常可用。和 Task 2 一起提交。
