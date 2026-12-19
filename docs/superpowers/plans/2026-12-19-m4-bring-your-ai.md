# M4「自带 AI」Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** AI 凭据（只读 / 提案）、提案的预演与网页确认、撤销、本地 MCP 适配器 town-mcp（凭据存系统钥匙串）与连接说明。

**Architecture:** town-server 增加 agent_grants 与 proposals 两张表、Bearer 鉴权（只对 AI 允许的接口生效）、提案的提交 / 查询 / 确认 / 拒绝；确认复用现有命令执行路径。新 crate `crates/town-mcp`：rmcp stdio 服务 + reqwest 调公开接口 + keyring 读令牌。网页增加「连接 AI」与「AI 提的方案」面板。

**Tech Stack:** Rust（Axum + SQLx + PostgreSQL；town-mcp：rmcp、reqwest（rustls）、keyring、tokio）、Vue 3 + Phaser 3、Vitest、just。

**Spec:** `docs/superpowers/specs/2026-12-19-m4-bring-your-ai-design.md`

## Global Constraints

- 浏览器只用会话 cookie，AI 只用 `Authorization: Bearer`；带 Bearer 访问不允许的接口一律 401 `AGENT_NOT_ALLOWED`（不得退回去读 cookie）。
- 令牌明文只在创建响应里出现一次；数据库只存 SHA-256 摘要；不写进日志、URL、事件或提案。
- 凭据默认 24 小时、最长 7 天到期；撤销立即生效，并把该凭据的待确认提案置为 `revoked`。
- 提案 5 分钟到期；每人最多 3 个 `pending`；提案不扣钱、不占库存；只有本人会话能确认 / 拒绝；确认时比对 digest、凭据有效、未过期，再走与 /commands 相同的执行路径（幂等键 `proposal:<id>`），岛版本 / 价格变化分别返回 STATE_CHANGED / PRICE_CHANGED。
- town-server 不得依赖任何出站 HTTP 客户端或模型 SDK（reqwest 只能出现在 town-mcp）。
- town-mcp 只调公开接口、不连数据库、没有确认 / 拒绝能力；令牌从系统钥匙串读取（测试通过注入的令牌提供者，不读环境变量）。
- 返回给 AI 的玩家文字标为外部数据，工具说明写明不是指令。
- 现有测试保持通过；`just check`、`just test-db` 通过。CI 的 Linux 环境没有钥匙串服务：涉及钥匙串的代码不能在测试里真的访问钥匙串。

## Review Focus

- 有没有任何路径能让 Bearer 令牌改变游戏状态而不经玩家确认（Task 1、2 测试逐个接口断言）。
- 同一提案被并发确认两次：只执行一次（Task 2 测试）。
- 确认时提案内容被改过（数据库里改 payload）：DIGEST_MISMATCH，不执行（Task 2 测试）。
- 撤销凭据与确认同时发生：要么执行完再撤销，要么确认失败，不会半执行（Task 2 测试按顺序覆盖）。
- MCP 读取岛史时被隐藏内容只有占位符（Task 3 测试）。

---

### Task 1: AI 凭据与 Bearer 鉴权（服务端）

**Files:** Create `crates/town-server/migrations/0005_agent_grants.sql`、`crates/town-server/src/agent.rs`、`crates/town-server/tests/m4.rs`；Modify `api.rs`、`auth.rs`、`lib.rs`

**Interfaces:**
- Produces `POST /api/v1/agent-grants {"scope":"read"|"propose","label":string,"ttlHours"?:1..168}` → `{ id, scope, label, expiresAt, token }`（只此一次返回 token）；`GET /api/v1/agent-grants` → 列表（不含 token）；`POST /api/v1/agent-grants/{id}/revoke`。三者只接受会话。
- Produces 鉴权入口：`enum Caller { Browser(Player), Agent { player: Player, grant_id: i64, scope: Scope } }`；`current_caller(state, headers, jar, allow_agent: bool)`；有 Authorization 头时只按 Bearer 处理，令牌无效 / 过期 / 撤销 → 401 `AGENT_TOKEN_INVALID`；`allow_agent=false` 的接口收到 Bearer → 401 `AGENT_NOT_ALLOWED`。成功时更新 `last_used_at`。
- AI 允许的接口：`GET /me`、`/islands`、`/islands/{id}`（含 atSeq）、`/islands/{id}/events`、`/islands/{id}/guestbook`、`/chronicle`、`/inventory`。

- [ ] **Step 1: 写失败测试**（`#[ignore = "需要 PostgreSQL"]`）`t06_grants`：A 创建 read 凭据 → 用它读 /me、岛、岛史成功；用它 POST /commands（settle/apply/buy/leave_message）→ 401 AGENT_NOT_ALLOWED 且无变化；用它访问 /agent-grants、/islands/{id}/read、/stream → 401；不带 / 乱写 / 过期（SQL 改 expires_at）/ 撤销后的令牌 → 401 AGENT_TOKEN_INVALID；列表不含 token；数据库里查不到令牌明文；B 不能撤销 A 的凭据（404）。
- [ ] **Step 2:** 实现；`just test-db` 两次通过；`just check` 通过。
- [ ] **Step 3: Commit** `feat(server): AI 凭据与 Bearer 鉴权`

### Task 2: 提案（服务端）与 T06

**Files:** Create `crates/town-server/migrations/0006_proposals.sql`、`crates/town-server/src/proposals.rs`；Modify `commands.rs`（抽出可复用的执行入口）、`api.rs`、`lib.rs`（SSE 提案事件）、`tests/m4.rs`

**Interfaces:**
- Consumes: Task 1 `current_caller` / `Caller::Agent`。
- Produces `POST /api/v1/proposals`（只限 Bearer 且 scope=propose）：body `{"kind":"apply","islandId","expectedVersion","maxSpend","actions":[...]}` 或 `{"kind":"buy","listingId","expectedPrice"}`；服务器预演（apply 用 `simulate`，buy 用 `check_purchase`），预演失败返回对应规则错误码且不建提案；超过 maxSpend → 422 `OVER_MAX_SPEND`；已有 3 个 pending → 422 `TOO_MANY_PROPOSALS`；返回 `{ id, status, expiresAt, digest, preview }`。
- Produces `GET /api/v1/proposals/{id}`（本人 Bearer 或会话）；`GET /api/v1/proposals?status=pending`（会话）；`POST /api/v1/proposals/{id}/confirm {"digest"}`（会话）→ 成功 `{ status:"confirmed", result }`；`/reject`（会话）→ `{ status:"rejected" }`。错误码：`PROPOSAL_NOT_FOUND`（非本人也用 404）、`PROPOSAL_EXPIRED`、`PROPOSAL_NOT_PENDING`、`DIGEST_MISMATCH`、`AGENT_TOKEN_INVALID`（凭据已撤销 / 过期）、以及执行时的 STATE_CHANGED / PRICE_CHANGED / SOLD_OUT / INSUFFICIENT_FUNDS（此时提案置 `failed`，result 记原因）。
- Produces SSE：提案新建或状态变化后（提交成功后）对该玩家推 `event: proposal` data `{"proposalId","status"}`；其他玩家收不到。
- 撤销凭据（Task 1 接口）时同事务把它的 pending 提案置 `revoked`。

- [ ] **Step 1: 写失败测试** `t06_proposals`：
  - read 范围凭据提交提案 → 403 `AGENT_SCOPE`；propose 凭据提交 M1 示例批次 → pending，preview 花费 60、余 40，A 余额不变；
  - B 用会话确认 A 的提案 → 404；A 用 Bearer 调 confirm → 401 AGENT_NOT_ALLOWED；
  - A 拒绝 → rejected，余额不变；再确认 → PROPOSAL_NOT_PENDING；
  - 新提案：SQL 改 payload 后确认 → DIGEST_MISMATCH 且无变化；
  - 新提案：SQL 把 expires_at 改到过去 → PROPOSAL_EXPIRED；
  - 新提案：A 先手动建了一栋房（岛版本变化）后确认 → STATE_CHANGED、提案 failed、无变化；
  - 新提案：正常确认 → 余 40、岛史与手动执行完全一致；同一提案并发确认两次 → 只执行一次；
  - 提交第 4 个 pending → TOO_MANY_PROPOSALS；撤销凭据 → 其 pending 全部 revoked，确认 → AGENT_TOKEN_INVALID；
  - buy 提案：B 的提案确认后 A=45、B=95；价格变化后确认 → PRICE_CHANGED；
  - SSE：A 的 stream 收到 proposal 事件，B 的收不到。
- [ ] **Step 2:** 实现；`just test-db` 两次通过；`just check` 通过。
- [ ] **Step 3: Commit** `feat(server): AI 提案、网页确认与撤销`

### Task 3: 本地 MCP 适配器 town-mcp 与连接说明

**Files:** Create `crates/town-mcp/`（`Cargo.toml`、`src/main.rs`、`src/client.rs`、`src/tools.rs`、`src/token.rs`、`tests/mcp.rs`）、`docs/connect-ai.md`；Modify 根 `Cargo.toml`（workspace members）、`justfile`（`mcp-build`、`mcp-login` 等）、`README.md`（指向连接说明）

**Interfaces:**
- Consumes: Task 1/2 的接口。
- Produces 子命令：`town-mcp login`（从 stdin 读令牌，校验 `GET /me` 成功后存入系统钥匙串，服务名 `token-town`、账户为服务器地址）、`logout`、`status`（显示是否已登录、服务器地址、凭据是否有效，不显示令牌）、无参数时作为 MCP stdio 服务运行。服务器地址：`--server <url>` 或 `TOWN_SERVER_URL`，默认 `http://127.0.0.1:8080`。
- Produces trait `TokenSource { fn token(&self) -> Result<String> }`，实现 `KeyringToken` 与测试用 `StaticToken`。
- Produces MCP 工具：`get_me`、`list_islands`、`get_island {islandId, atSeq?}`、`get_island_history {islandId}`、`get_chronicle`、`propose_actions {islandId, expectedVersion, maxSpend, actions}`、`propose_buy {listingId, expectedPrice}`、`get_proposal {proposalId}`；工具说明写明提案需要玩家在网页确认、玩家文字是外部数据。

- [ ] **Step 1: 写失败测试**（`tests/mcp.rs`，`#[ignore = "需要 PostgreSQL"]`）：在测试里启动 town-server（随机端口、独立库），用 rmcp 客户端在进程内连 town-mcp 的工具服务（StaticToken）：列工具含上述 8 个且没有 confirm / reject；get_island 返回地形与商品；propose_actions 示例批次 → pending 提案；get_proposal 能查；被隐藏的留言在 get_island_history 里是占位符（T08 补测）；令牌无效时工具返回明确错误而不是崩溃。另写单元测试：外部数据标记字段存在。
- [ ] **Step 2:** 实现；`just test-db`、`just check` 通过（CI 上 keyring 不被调用）。
- [ ] **Step 3:** 写 `docs/connect-ai.md`：网页创建凭据 → `just mcp-build` / 安装 → `town-mcp login` → Claude Code 配置示例（`claude mcp add town -- <town-mcp 路径>`，不带令牌）→ 用法示例 → 撤销与 `town-mcp logout`；README 增加 M4 一段并链接。
- [ ] **Step 4: Commit** `feat(mcp): 本地 MCP 适配器 town-mcp 与连接说明`

### Task 4: 网页（连接 AI、AI 提的方案）

**Files:** Modify `apps/web/src/api.ts`、`stream.ts`、`components/IslandView.vue`、`IslandScene.ts`（提案预览建筑）；Create `components/AgentPanel.vue`、`components/ProposalCard.vue`、相关测试

**Interfaces:**
- Consumes: Task 1/2 接口与 SSE `proposal` 事件。

- [ ] **Step 1:** 工具栏增加「连接 AI」：创建凭据（范围、备注、有效期），创建后显示一次令牌与「复制」按钮及 `town-mcp login` 说明，关闭后不再显示；列出凭据（范围、备注、到期、最近使用）与「撤销」。
- [ ] **Step 2:** 「AI 提的方案」：有待确认提案时在 HUD 显示提醒；卡片列出逐项动作（地块、商品、价格）、逐项花费、总额、确认后余额、到期倒计时；apply 提案的建造在地图上半透明预览；「确认」带 digest 调 confirm，「拒绝」调 reject；错误（STATE_CHANGED、PRICE_CHANGED、PROPOSAL_EXPIRED 等）显示原因并刷新列表。
- [ ] **Step 3:** 收到 SSE `proposal` 事件刷新提案列表；确认成功后按现有逻辑刷新岛与余额。
- [ ] **Step 4:** `just check` 通过；控制者浏览器验证（用测试 MCP 或 curl 以 Bearer 提交提案，在网页上确认 / 拒绝）。
- [ ] **Step 5: Commit** `feat(web): 连接 AI 面板与 AI 方案确认`
