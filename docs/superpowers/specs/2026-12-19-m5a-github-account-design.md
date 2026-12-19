# M5a 账号：GitHub 登录、绑定与找回

上位方案：[共建世界整体方案](2026-12-19-co-creation-design.md) §3、§10a、§11。

## 1. 为什么做

共建世界里，合并的 PR 要发奖给游戏里的玩家，所以需要知道「这个 GitHub 账号是哪位玩家」。同时，现在玩家身份只靠一个浏览器 cookie：换浏览器、清 cookie 就再也回不到自己的岛（M4 真实客户端测试时已经发生）。绑定 GitHub 后，用 GitHub 登录就能找回。

## 2. 目标与非目标

**目标**

1. 已登录的玩家能在网页上「绑定 GitHub」；网页上显示已绑定的 GitHub 用户名。
2. 已绑定的玩家在任何浏览器里点「用 GitHub 登录」，就回到自己的岛。
3. 新玩家用邀请链接入驻时，可以选择「用 GitHub 入驻」：昵称照填，入驻同时完成绑定。
4. 没有绑定的玩家丢了登录时，运营用命令生成一次性登录链接帮他找回。
5. 服务器没配置 GitHub 时（社区自建服），所有 GitHub 入口隐藏，其余照常可玩。

**非目标**

- 用 GitHub 登录直接注册新玩家（不带邀请码）：第一阶段仍是邀请制。
- 解绑、换绑：本期不做。绑错了由运营处理（见 §6 的只读查询，数据库层面处理留到后台）。
- Steam 登录、PR 发奖（M5b）。

**反目标**

- 一个 GitHub 账号对应两个玩家，或一个玩家绑两个 GitHub 账号。
- 登录链接、OAuth 授权码、GitHub 访问令牌出现在日志、库表明文或错误信息里。
- OAuth 回调可被伪造（缺 state 校验）导致登录别人的岛或把别人的 GitHub 绑到自己身上。

## 3. 方案选择

| 方案 | 做法 | 取舍 |
|---|---|---|
| **A 网页 OAuth（采用）** | 浏览器跳转 GitHub 授权，回调到服务器，服务器用授权码换令牌并读取用户 | 玩家最熟悉，一次点击；需要注册 GitHub OAuth App 并配置回调地址 |
| B 设备码流程 | 玩家在 GitHub 页面输入一串码 | 不需要回调，适合以后的桌面版；网页上步骤多、体验差 |
| C 第三方身份服务 | 接 Auth0 之类 | 多一个外部依赖和账号，开源自建服难以复现 |

选 A：首阶段在网页上邀请小圈子，体验最顺。桌面版需要时再加 B，复用同一张绑定表。

## 4. 设计

**配置**（环境变量，缺任一项即视为未启用 GitHub）

- `TOWN_GITHUB_CLIENT_ID`、`TOWN_GITHUB_CLIENT_SECRET`：GitHub OAuth App 的凭据。秘钥只从环境变量读，不进代码、不进日志。
- 回调地址由已有的 `TOWN_PUBLIC_URL` 推出：`<TOWN_PUBLIC_URL>/auth/github/callback`。
- `TOWN_GITHUB_OAUTH_BASE`、`TOWN_GITHUB_API_BASE`：默认 `https://github.com`、`https://api.github.com`；测试时指向本地假服务。

**数据**　新表 `external_identities`，为以后的 Steam 登录复用：

- `player_id`、`provider`（本期只有 `github`）、`subject`（GitHub 用户的数字 id，不可变）、`login`（GitHub 用户名，仅展示，每次登录刷新）、`created_at`。
- 唯一约束：(`provider`, `subject`) 与 (`player_id`, `provider`)。

新表 `login_links`：一次性登录链接，只存摘要；`player_id`、`token_hash`、`expires_at`（15 分钟）、`used_at`。

**流程**

1. `GET /auth/github/start?intent=login|bind|join[&code=邀请码&nickname=昵称]`：生成随机 state，与意图和入驻信息一起放进 10 分钟有效、HttpOnly、SameSite=Lax、路径限定为 `/auth/github` 的短期 cookie（state 只存摘要），然后 302 到 GitHub 授权页（只申请最小权限，不申请任何 scope）。`bind` 必须已登录。
2. `GET /auth/github/callback?code&state`：校验 state 与 cookie 一致且未过期，用完即删 cookie；服务器用授权码换访问令牌，读 `GET /user` 取 `id` 与 `login`，随后丢弃令牌（不存库）。按意图：
   - `login`：找到绑定的玩家 → 签发会话 cookie（与入驻相同，30 天）→ 跳到他的岛。找不到 → 跳回首页并显示「这个 GitHub 还没有绑定任何岛」。
   - `bind`：当前玩家没绑过、该 GitHub 也没被别人绑 → 写入绑定 → 跳回岛并提示成功；否则中止并提示原因（`GITHUB_ALREADY_BOUND` / `PLAYER_ALREADY_BOUND`），不改任何数据。
   - `join`：在一个事务里兑换邀请码、创建玩家与岛、写绑定（与现有入驻规则相同）；该 GitHub 已绑定别的玩家时整体中止，邀请码不被消耗。
3. 任何失败（GitHub 拒绝授权、换令牌失败、state 不符）都跳回网页并显示一条中文原因，不留半截数据。
4. `GET /api/v1/me` 增加 `github: { login } | null`；`GET /api/v1/auth/providers` 返回 `{ github: bool }`，网页据此决定是否显示入口（未登录也可访问）。

**运营一次性登录链接**

- `town-server login-link <玩家 id>`：打印 `<TOWN_PUBLIC_URL>/login?token=…`，15 分钟内有效，用一次即作废。
- `POST /api/v1/login-links/redeem {token}`：成功则签发会话 cookie。网页的 `/login` 页读取 URL 里的 token 后立即调用并用 `history.replaceState` 抹掉地址栏里的 token。

**网页**

- 首页（未登录）：GitHub 已启用时显示「用 GitHub 登录」。
- 入驻页：昵称下方加「用 GitHub 入驻」按钮（与现有「入驻」并列）。
- 岛上：一个「账号」入口（点击左上角自己的名字或工具栏里），显示昵称、已绑定的 GitHub 用户名或「绑定 GitHub」按钮，以及「退出登录」。
- 回调结果通过跳转后的提示条显示。

**安全要点**

- state 只能用一次，cookie 在回调里删除；回调只接受 GET 且不读取其他参数。
- 跳转目标只能是本站固定路径，不接受外部传入的 redirect 地址。
- 服务器对 GitHub 的 HTTP 请求设超时（10 秒），不跟随跨主机重定向。
- 这是游戏服务器首次对外发 HTTP 请求：只允许访问上述两个 GitHub 地址；仍不调用任何 AI 模型（M4 的 T10 改写为「服务器不调用模型」，对外请求仅限身份提供方）。

## 5. 验收

- 用假的 GitHub 服务做集成测试，覆盖：登录成功、未绑定登录、绑定成功、重复绑定两种冲突、`join` 成功与 GitHub 已被绑定时邀请码不被消耗、state 缺失 / 不符 / 过期 / 重放、GitHub 换令牌失败。
- 未配置 GitHub 时 `/auth/providers` 返回 false，`/auth/github/*` 返回 404。
- 一次性登录链接：成功、过期、重复使用、伪造。
- 浏览器验证：绑定 → 换一个浏览器上下文用 GitHub 登录回到原岛（真实 GitHub 需要作者注册 OAuth App，见 §6）；一次性登录链接找回。
- `just check`、`just test-db` 通过。

## 6. 需要作者做的

- 真实验收前，在 GitHub 上注册一个 OAuth App（Homepage `http://127.0.0.1:8080`，回调 `http://127.0.0.1:8080/auth/github/callback`），把 Client ID 和 Client Secret 设为环境变量。这一步由作者本人完成，秘钥不经过 Claude。

## 7. 留给实现方

账号面板的具体样式与位置、提示文案、表和接口里次要字段的命名。
