# 远程 MCP：浏览器授权连接 AI

上位方案：[M4 自带 AI](2026-12-19-m4-bring-your-ai-design.md)、[M5a 账号](2026-12-19-m5a-github-account-design.md)。

## 1. 为什么做

M4 的连接方式要求玩家克隆仓库、装 Rust、`just mcp-build` 编译 `town-mcp`，再把网页上复制的 `tt_…` 凭据粘到命令行。上线后第一次给别的机器接 AI 就卡住了：机器上没有仓库、没有 `just`、没有 `town-mcp`。普通玩家走不通。

目标是：**玩家不装任何东西、不复制任何凭据**，一条命令加浏览器里点一次「允许」就把自己的 AI 连进小镇。

## 2. 目标、非目标、反目标

**目标**

1. 游戏服务器在 `<TOWN_PUBLIC_URL>/mcp` 提供远程 MCP（Streamable HTTP），工具与现在的 `town-mcp` 完全相同。
2. 服务器实现 MCP 授权规范要求的 OAuth 2.1 授权服务：受保护资源元数据、授权服务器元数据、动态客户端注册、授权码 + PKCE、刷新令牌。
3. 玩家在 Claude Code 里执行 `claude mcp add --transport http town <TOWN_PUBLIC_URL>/mcp`，再在 `/mcp` 里选 town 授权：浏览器打开 Token Town 授权页，玩家选「只读」或「读取 + 提案」，点「允许」，完成。
4. **授权一次，连接保持 30 天**（用户决定）。期间访问凭据 24 小时有效，Claude Code 用刷新令牌自动换新，玩家无感。30 天到期后需要重新点一次「允许」。
5. 授权得到的连接出现在「连接 AI」面板的「我的凭据」列表里，可随时撤销，撤销后立即失效（访问与刷新都失效）。
6. 「连接 AI」面板改成面向玩家：默认展示远程连接的一条命令与地址；手动创建凭据 + 本地 `town-mcp` 收进「高级」。
7. 其他支持 MCP 远程授权的客户端（Claude 桌面版、claude.ai 自定义连接器、Cursor 等）用同一个地址也能连。不为它们单独适配，验收只要求 Claude Code。

**非目标**

- 删除本地 `town-mcp`：保留，给自建服、离线开发和不支持远程 MCP 的客户端用。
- 客户端 ID 元数据文档（CIMD）：需要服务器去抓取任意 URL，违反 T10「对外 HTTP 只发给已配置的身份提供方」。只做动态注册（DCR），Claude Code 默认就走 DCR。
- 机密客户端（带 client secret）、预注册客户端。
- 在授权页上注册新玩家：没登录的人只能先登录（GitHub 或已有会话），不能借授权页绕过邀请制。
- 限流：本期不做全局限流，只对动态注册做数量与长度上限和过期清理（见 §5.3）。

**反目标**

- 访问令牌、刷新令牌、授权码以明文出现在库表、日志或错误信息里。
- AI 通过远程 MCP 能做到本地 `town-mcp` 做不到的事（确认、拒绝提案、留言、领委托等）。
- 别的网站能借玩家的浏览器会话替他点「允许」（CSRF、点击劫持），或者授权码被发往未注册的地址（开放重定向）。
- 一个刷新令牌被偷后能无限续命：必须轮换，旧令牌重放即整条连接作废。
- 远程 MCP 只能在 Claude Code 上用、换个标准客户端就连不上（实现偏离规范）。

## 3. 方案选择（用户已选 A）

| 方案 | 做法 | 取舍 |
|---|---|---|
| **A 远程 MCP + 浏览器授权（采用）** | 服务器提供 `/mcp` 与 OAuth 授权服务；Claude Code 自动发现、注册、打开浏览器 | 零安装、零复制，凭据由客户端保管；工作量最大（OAuth 授权服务） |
| B 远程 MCP + 带凭据的命令 | 面板生成 `claude mcp add … --header "Authorization: Bearer tt_…"` | 工作量小；凭据明文写进客户端配置文件，倒退回 M4 之前 |
| C 发预编译 `town-mcp` | Release 发三平台程序 + 安装脚本 | 免编译，但仍要下载、login、add 三步 |

## 4. 已确认的客户端行为（Claude Code 官方文档，2026-12-19）

- 收到 401/403 即认为需要授权；按 RFC 9728 `/.well-known/oauth-protected-resource` → RFC 8414 `/.well-known/oauth-authorization-server` 发现。规范要求 401 带 `WWW-Authenticate: Bearer resource_metadata="…"`，我们照做。
- 默认用 DCR（RFC 7591）注册公共客户端。
- 回调地址形如 `http://localhost:<随机端口>/callback`（某个版本曾发 `127.0.0.1`）。**服务器必须接受任意端口的回环地址**（RFC 8252 §7.3），只比较协议、主机、路径。
- 授权服务器元数据的 `scopes_supported` 里有 `offline_access` 时，Claude Code 才会请求它并拿刷新令牌。
- 客户端会校验授权回调里的 `iss`（RFC 9207），所以回调必须带 `iss`，且等于元数据里的 `issuer`。
- 访问令牌过期返回 401 时，客户端用刷新令牌换新、重连、重试一次。
- 规范要求客户端带 PKCE S256 与 RFC 8707 `resource`；文档未明说 Claude Code 是否带 `resource`，服务器对 `resource` **可选但若带了必须匹配**。

## 5. 设计

### 5.1 地址一览

所有地址都由 `TOWN_PUBLIC_URL` 推出（下称 `<P>`），`issuer` = `<P>`。

| 地址 | 作用 |
|---|---|
| `GET /.well-known/oauth-protected-resource`、`GET /.well-known/oauth-protected-resource/mcp` | `{resource: "<P>/mcp", authorization_servers: ["<P>"], scopes_supported: ["read","propose"], bearer_methods_supported: ["header"]}` |
| `GET /.well-known/oauth-authorization-server` | `issuer`、`authorization_endpoint: <P>/oauth/authorize`、`token_endpoint: <P>/oauth/token`、`registration_endpoint: <P>/oauth/register`、`revocation_endpoint: <P>/oauth/revoke`、`response_types_supported: ["code"]`、`grant_types_supported: ["authorization_code","refresh_token"]`、`code_challenge_methods_supported: ["S256"]`、`token_endpoint_auth_methods_supported: ["none"]`、`scopes_supported: ["read","propose","offline_access"]`、`authorization_response_iss_parameter_supported: true` |
| `POST /oauth/register` | 动态注册公共客户端 |
| `GET /oauth/authorize` | 网页（SPA 视图）：授权确认页 |
| `GET /api/v1/oauth/authorize?…` | 授权页用：校验参数，返回客户端名、请求范围；只接受浏览器会话 |
| `POST /api/v1/oauth/authorize` | 授权页「允许 / 拒绝」：返回要跳转的回调地址；只接受浏览器会话 |
| `POST /oauth/token` | 授权码换令牌、刷新令牌换令牌（`application/x-www-form-urlencoded`） |
| `POST /oauth/revoke` | RFC 7009 撤销（`claude mcp logout` 会调），对未知令牌也返回 200 |
| `POST/GET/DELETE /mcp` | 远程 MCP；无有效 Bearer → 401 + `WWW-Authenticate` |

OAuth 端点的错误按 RFC 6749 返回 `{error, error_description}`，不用游戏的 `{code, message}` 格式。

### 5.2 数据

**连接就是一条 AI 凭据**：在 `agent_grants` 上扩展，而不是另建一张并行的表。这样「我的凭据」列表、撤销、`last_used_at`、`current_caller` 鉴权全部原样复用。

迁移（编号取合并时 main 上的下一个空号；运营后台分支也在加迁移，合并前对一下）：

- `agent_grants` 新增：
  - `kind TEXT NOT NULL DEFAULT 'manual' CHECK (kind IN ('manual','oauth'))`
  - `oauth_client_id BIGINT NULL REFERENCES oauth_clients(id)`
  - `refresh_token_hash BYTEA NULL UNIQUE`、`prev_refresh_token_hash BYTEA NULL UNIQUE`
  - `connection_expires_at TIMESTAMPTZ NULL`
  - `refresh_rotated_at TIMESTAMPTZ NULL`（上一次轮换的时间，用于 5.6 的宽限期）
- 原约束 `expires_at <= created_at + 7 days` 改为分类型：`manual` 保持 7 天；`oauth` 要求 `connection_expires_at <= created_at + 30 days` 且 `expires_at <= connection_expires_at`；`oauth` 行这三列非空，`manual` 行为空。
- 新表 `oauth_clients`：`id`、`client_id TEXT UNIQUE`（随机，非自增可猜）、`client_name TEXT`（≤ 64 字，清洗同 label）、`redirect_uris TEXT[]`、`created_at`、`last_authorized_at NULL`。
- 新表 `oauth_codes`：`code_hash BYTEA PRIMARY KEY`、`client_id`、`player_id`、`world_id`、`scope`、`redirect_uri`、`code_challenge`、`resource NULL`、`expires_at`（10 分钟）、`used_at NULL`。

**每位玩家每个客户端只保留一条授权连接**：同一 `oauth_client_id` 给同一玩家再次换码成功时，在同一事务里撤销旧的那条。每位玩家同时有效的 `oauth` 连接最多 10 条，超出时授权页报错「授权连接太多，先撤销一些」。（实现者决定）

刷新时**原地轮换**同一行：新 `token_hash`、`expires_at = min(now + 24h, connection_expires_at)`、旧刷新摘要挪到 `prev_refresh_token_hash`、写新 `refresh_token_hash`。行 id 不变，所以面板上始终是一条。

### 5.3 动态注册

- 只接受公共客户端：`token_endpoint_auth_method` 缺省或为 `none`，其他值拒绝（`invalid_client_metadata`）。
- `redirect_uris` 1–5 个，每个必须是：`http://localhost|127.0.0.1|[::1]:<任意端口>/<路径>`，或 `https://…`。拒绝带 fragment、`http` 非回环、其他协议。
- `client_name` 可缺省（显示「未命名的 AI 客户端」）；超长截断。授权页上显示时标明「名字由客户端自报」。
- 返回 `client_id`、`client_id_issued_at`、`redirect_uris`、`token_endpoint_auth_method: "none"`、`grant_types`、`response_types`。
- 从未完成过授权（`last_authorized_at` 为空）且注册超过 24 小时的客户端，在每次注册时顺带清理（无后台任务）。

### 5.4 授权页与同意

1. 客户端把浏览器带到 `GET /oauth/authorize?response_type=code&client_id&redirect_uri&code_challenge&code_challenge_method=S256&state&scope&resource`。服务器返回 SPA，`App.vue` 增加 `/oauth/authorize` 视图。
2. 视图调用 `GET /api/v1/oauth/authorize?<同样的参数>`：
   - `client_id` 不存在或 `redirect_uri` 不匹配已注册地址（回环地址忽略端口比较）→ 页面直接显示错误，**不跳转**（防开放重定向）。
   - 其余参数错误（缺 PKCE、方法不是 S256、`response_type` 不是 code、`resource` 不是 `<P>/mcp` 或 `<P>`）→ 返回带 `error` 的回调地址，页面跳过去。
   - 没登录 → 页面显示「先进入你的岛」：GitHub 已配置时给「用 GitHub 登录」按钮（登录后回到本页，见 5.5），否则提示用原来的浏览器打开或找运营要登录链接。
   - 成功 → 返回 `{clientName, redirectHost, requestedScope, player: {nickname}}`。
3. 页面显示：「〈客户端名〉想连接 〈昵称〉 的岛」、回调主机、两档范围。范围语义同现有凭据：`propose` 包含 `read`。客户端请求里含 `propose` 或没写范围 → 默认选「读取 + 提案」；只请求 `read` → 默认「只读」。玩家可以任选一档，包括比请求的低或高（实现者决定）、「连接有效 30 天，可随时在『连接 AI』里撤销」、「允许」「拒绝」。
4. 「允许」→ `POST /api/v1/oauth/authorize`（JSON，带全部原参数和玩家选的 scope）。服务器再次全部校验，生成授权码（只存摘要），返回 `redirect_uri?code=…&state=…&iss=<P>`；「拒绝」返回 `?error=access_denied&state=…&iss=<P>`。页面 `location.assign` 过去。
5. 防护：`/oauth/authorize` 页面响应头 `X-Frame-Options: DENY` 和 `Content-Security-Policy: frame-ancestors 'none'`；POST 只收 `application/json`（跨站表单发不出 JSON），会话 cookie 已是 SameSite=Lax；页面带 `no-referrer`。

### 5.5 登录后回到授权页

GitHub 登录流程增加可选 `return_to`：只接受以 `/oauth/authorize?` 开头的站内相对路径，随 state 一起存进现有的 `town_oauth` cookie，回调成功后 302 回去。其他值一律忽略。

### 5.6 令牌端点

- `grant_type=authorization_code`：校验 `code`（未用、未过期、摘要匹配）、`client_id`、`redirect_uri` 与授权时完全一致、`code_verifier` 的 S256 等于 `code_challenge`、`resource`（若授权时带了则必须相同）。原子地标记 `used_at`；同一授权码第二次使用 → `invalid_grant`，并撤销由它发出的连接（RFC 6749 §4.1.2）。成功后插入一条 `kind='oauth'` 的 `agent_grants`：`label` = 客户端名，`connection_expires_at = now + 30 天`，`expires_at = now + 24h`，scope 为玩家选的那档。**总是发刷新令牌**，不管客户端是否请求了 `offline_access`：用户要的是「授权一次保持 30 天」。元数据里仍列出 `offline_access`，因为 Claude Code 看到它才会去拿刷新令牌。（实现者决定）
- `grant_type=refresh_token`：按 `refresh_token_hash` 找到未撤销、`connection_expires_at > now` 的行，且 `oauth_client_id` 与请求的 `client_id` 一致 → 原地轮换（见 5.2）。命中的是 `prev_refresh_token_hash`：
  - 距 `refresh_rotated_at` 不超过 60 秒 → 视为客户端没收到上次响应或并发重试，再轮换一次照常返回（上一组新令牌随之失效）。
  - 超过 60 秒 → 视为重放：撤销整条连接，返回 `invalid_grant`。
  （实现者决定：严格的立即作废会让网络抖动把玩家无声断开；60 秒宽限换来的风险是偷到旧刷新令牌的人只有一分钟窗口。）
- 所有「撤销整条连接」（玩家撤销、重放、授权码重复使用、同客户端重新授权替换）都走现有 `revoke_grant` 的同一逻辑：同一事务里把这条凭据提交的待确认提案一并作废，锁顺序与现有实现一致。
- `POST /oauth/revoke`：给的是刷新令牌或 `tt_` 访问令牌都撤销整条连接（`claude mcp logout` 的场景）。
- 返回 `{access_token, token_type: "Bearer", expires_in, refresh_token, scope}`，`scope` 为玩家选的那档加 ` offline_access`，`Cache-Control: no-store`。
- 访问令牌就是现有的 `tt_` + 64 位十六进制格式，`current_caller` 不用改就认；刷新令牌用另一个前缀（`ttr_`），放进 Authorization 头会被 `parse_bearer` 拒绝。

### 5.7 /mcp 本身

- 用 rmcp 3.16 的 `transport-streamable-http-server`（`StreamableHttpService`），挂在 town-server 的路由上。已确认它有 `json_response` 与 Origin/Host 校验配置：开 JSON 响应、不开会话（不开长连接 SSE），这样现有 nginx 的 60 秒超时和 Caddy 都不用改。`allowed_hosts` 要放行 `TOWN_PUBLIC_URL` 的主机，否则生产域名会被它默认拒掉。处理函数从请求上下文里取 HTTP 请求头拿到本次的 Bearer。
- 鉴权：复用 `current_caller(allow_agent=true)`，但**只接受 Bearer**（无 Authorization 头 → 401 + `WWW-Authenticate: Bearer resource_metadata="<P>/.well-known/oauth-protected-resource/mcp"`，不回落 cookie）。令牌无效同样 401。
- 带 `Origin` 头且不等于 `<P>` 的源 → 403（规范要求，防 DNS 重绑定）。不带 `Origin` 放行（Claude Code 不带）。
- 工具：与 `town-mcp` 共用同一份工具定义（工具列表、参数、外部文字包装、提示文案）。实现上把 `town-mcp` 的工具与 HTTP 客户端抽成不依赖 `keyring` 的部分，town-server 依赖它；远程工具调用时用**本次请求的 Bearer** 回调本机 `/api/v1`（`127.0.0.1:<监听端口>`），所以范围检查、提案只能本人确认等规则只有一处实现。本机地址取服务器实际绑定的端口（启动时由 listener 得到，放进 `AppState`），协议用 `http://127.0.0.1`，现有 `check_server` 已允许回环用 http。共享的 HTTP 客户端要支持「每次调用给令牌」。服务器镜像不能因此多出 keyring/dbus 依赖。
- 服务端 `instructions` 与本地版相同。

### 5.8 网页

**「连接 AI」面板**改为：

```
连接 AI
把你自己的 AI 客户端接进来。AI 只能读取和提出方案，每个方案都要你在这里确认。

Claude Code：在终端运行
┌──────────────────────────────────────────────────────────┐
│ claude mcp add --transport http town https://…/mcp   [复制] │
└──────────────────────────────────────────────────────────┘
然后在 Claude Code 里输入 /mcp，选 town，浏览器会打开授权页，点「允许」。

其他支持 MCP 的客户端：添加远程服务器，地址填  https://…/mcp  [复制]

我的凭据
  [读取+提案] Claude Code   授权连接 · 到期 01-18 · 刚刚用过   撤销
  …
▸ 高级：手动创建凭据（本地 town-mcp 使用）
```

列表里 `oauth` 行显示「授权连接」与 `connection_expires_at`，`manual` 行照旧。

### 5.9 部署与配置

- 无新增环境变量。`TOWN_PUBLIC_URL` 必须是玩家能访问的 https 地址（本地开发可以是 `http://127.0.0.1:…`）。
- nginx 示例与 Caddy 都是整站转发，`/mcp`、`/oauth/*`、`/.well-known/*` 不需额外配置；文档里注明这一点。

## 6. 测试与验收

**数据库测试（town-server）**

- 元数据两份文档字段正确，地址由 `TOWN_PUBLIC_URL` 推出。
- 注册：回环任意端口、https 通过；`http://example.com`、`javascript:`、带 fragment、6 个地址、机密客户端方法被拒。过期未用客户端被清理。
- 授权：未知 client、回调不匹配 → 不给跳转地址；缺 PKCE / plain 方法 → 带 error 的跳转；未登录 → 401；AI Bearer 调授权接口 → AGENT_NOT_ALLOWED。
- 回环端口：注册 `http://localhost:1234/callback`，授权用 `:5678` 通过；换路径或主机失败。
- 令牌：正确流程拿到可用的 `tt_` 令牌并能调 `/api/v1/me`；错误 verifier、换了 redirect_uri、过期码、重复用码（且撤销连接）全部 `invalid_grant`。
- 刷新：轮换后旧访问令牌失效、新的可用；60 秒内重用上一个刷新令牌 → 再轮换成功；超过 60 秒重放 → 连接被撤销且其待确认提案作废；超过 `connection_expires_at` 不能刷新；撤销后不能刷新；别的 client_id 拿来刷新失败。
- 同客户端重新授权替换旧连接；第 11 条连接被拒。
- 约束：`oauth` 行 30 天上限、`manual` 行 7 天上限仍然生效。
- 撤销端点：撤销刷新令牌后整条连接失效；未知令牌返回 200。
- `/mcp`：无头 → 401 且带 `resource_metadata`；cookie 不算；错误 Origin → 403；read 范围调提案工具失败；工具列表与本地版一致、不含 confirm/reject（T06）。

**前端测试（Vitest）**：授权页的三种状态（错误不跳转、未登录、可同意），同意后跳到返回的地址；面板展示命令与授权连接条目。

**真实客户端验收**

1. 本地：`TOWN_PUBLIC_URL=http://127.0.0.1:8081` 起服务，用真实 Claude Code `claude mcp add --transport http town-local http://127.0.0.1:8081/mcp`，`/mcp` 授权，调 `get_me`、提交一个提案并在网页确认。
2. 撤销后 Claude Code 调用失败并提示重新授权。
3. 上线后在生产地址再走一遍（由用户操作）。

## 7. 留给实现者的决定

- rmcp Streamable HTTP 服务端的具体接法、无状态与 JSON 响应的配置项。
- 工具代码的拆分方式（新 crate 或给 `town-mcp` 加 feature），只要服务器不带 keyring。
- 授权页的视觉细节，沿用暖木牌风格与现有组件。
- 清理过期 `oauth_codes` 的时机（随写入顺带清理即可）。
