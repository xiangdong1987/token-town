# Token Town · 技术方案

v0.2 讨论稿 · 2026-12-18 · [游戏设计](game-design.md) · [开发交接](../README.md)

## 1. 部署形态

游戏规则、权威服务端和本地 MCP 适配器使用 Rust。建议先用 Axum + Tokio + SQLx + PostgreSQL 实现 10 人试玩。一个服务进程加一个数据库。Vue 3、Vite、TypeScript 和 Phaser 3 只负责界面、地图和输入。后续桌面候选为 Tauri 2，先测再定。详见[开源与 Steam](release.md)。

~~~text
浏览器 / 桌面候选（相同前端）──── HTTPS + SSE ───┐
                                               ├─ town-server ── PostgreSQL
玩家 AI ── MCP stdio ── town-mcp ── 限权 HTTPS ──┘       │
                                                    town-core
town-server ── HTTPS ──> GitHub（可选，仅登录与绑定）
~~~

游戏服务不调用模型，不收模型密钥，不接收整段对话。服务器的对外 HTTP 请求只发给已配置的身份提供方（GitHub：`TOWN_GITHUB_OAUTH_BASE`、`TOWN_GITHUB_API_BASE`），超时 10 秒、不跟随重定向；没配置 GitHub 时不发任何对外请求。例外是运营手动执行的发奖命令 `town-server award`：它向 GitHub（`TOWN_GITHUB_API_BASE`）读取贡献仓库公开的 PR 信息（作者、是否已合并），不需要配置 GitHub 登录，只在命令运行时发生。模型调用发生在玩家选择的客户端，额度由玩家管理。服务器、数据库、备份和网络仍有成本。纯手机玩家可全程手动操作。

### 1.1 独立仓库布局与依赖方向

| 路径 | 职责 | 引入阶段 |
|---|---|---|
| crates/town-core | 无界面纯 Rust 规则、地图、整数经济、命令校验、事件和回放。输入显式传入时间、种子与规则版本。禁止依赖数据库、MCP 或平台 SDK | M0 起 |
| crates/town-server | 身份、授权、HTTP、SSE、数据库迁移和事务，调用 core。预览和提交共用规则，提交前在事务内重读状态 | M0 起 |
| apps/web | 浏览器与桌面共享的画面及交互，从服务端契约生成或校验 TS 类型。用服务端预览显示费用和合法性 | M1 |
| apps/desktop | Tauri Rust 外壳候选，装载本地打包的前端，通过受限接口提供窗口和可选平台能力 | D1 试验 |
| crates/town-mcp | 独立 Rust 可执行文件，工具参数映射到公开 API，不能直连数据库或代玩家批准 | M4 |
| crates/town-assets | 贡献素材（`contrib/` 下的 PNG 与说明文件）的校验、预览与目录检查，命令行 `town-assets check` / `check-all`；`town-core`、`town-mcp` 复用同一套校验。与 PR 自动检查同源，见 [co-creation-ops.md](co-creation-ops.md) | M5b |

按阶段创建目录。根 Cargo workspace 默认只构建跨平台公共目标，桌面实验独立清单和 CI。锁定 Rust 工具链、Cargo.lock 和前端依赖锁文件。核心输出是事件与变更集，事务成功后才广播。相同输入和规则版本必须产生稳定结果，回放按事件落地，不依赖哈希表遍历顺序、浮点金钱或本机时区。M1 用固定种子覆盖地形、费用和结果事件的回归测试。暂不为浏览器引入第二份规则或 WASM 构建。

## 2. 状态和数据边界

| 表 | 核心字段与约束 |
|---|---|
| worlds、players、memberships | 世界起始 UTC、公开昵称、世界成员关系、余额、上次领取委托日。成员主键为世界与玩家，余额非负 |
| islands | id、world_id、owner_id、terrain_v1、version。世界内主人唯一，归属必须对应成员。首次生成后保存完整地形，确保河岸附近至少有三个可用相邻草格 |
| buildings | id、island_id、x、y、kind、creator_id、created_at、content_id。坐标 0–31，岛内格子唯一。住宅和商店按类型部分唯一，树数量在锁岛后校验 |
| listings | id、shop_id 唯一、content_id、icon、price、stock、version。价格 1–20，库存 0–20，修改时版本递增 |
| purchases | id、world_id、buyer_id、seller_id、listing_id、unit_price、成交时的快照（店名、商品名、图标、单价、卖家岛）、created_at。内容版本引用待内容表落地后再补。首版每次一件，直接作为背包凭证 |
| ledger | id、command_id、member、delta、reason、balance_after。入驻、花费、领取和交易均记账，交易两行差额合计为零 |
| content | id、作者、岛、类型、正文、审核状态。名称、介绍、手记、留言分开，历史引用不可变版本，撤下文本统一隐藏 |
| commands、proposals | 主体、请求键、载荷摘要、结果。提案另存计划、版本、花费上限、到期时间、状态、发起凭据。主体与请求键唯一 |
| events | island_id、seq、world_id、command_id、type、actor_id、occurred_at、schema_version、payload。每岛 seq 唯一递增，同一成交跨岛记录关联同一个 purchase_id |
| invites、sessions、agent_grants、reports | 单次邀请、会话、限权凭据、举报。只保存随机密钥摘要，记录有效期与撤销状态 |
| external_identities | player_id、provider（目前只有 `github`）、subject（提供方的不可变数字 id）、login（仅用于展示，每次登录刷新）、created_at。唯一约束 (provider, subject) 与 (player_id, provider)，以后 Steam 复用。迁移 0010_accounts.sql |
| login_links | player_id、token_hash（只存 SHA-256）、expires_at（15 分钟）、used_at。只能用一次，由运营命令生成。迁移 0010_accounts.sql |
| oauth_states_used | state_hash 主键、expires_at。防止 OAuth state 重放，过期行在下一次回调时清理。迁移 0011_oauth_states.sql |
| pr_awards | repo（小写 owner/name）、pr_number、admin_action_id、player_id、amount（1–100 000）、created_at。主键 (repo, pr_number)：同一仓库同一 PR 只发一次。只追加（触发器禁止改删）。迁移 0021_pr_awards.sql |
| award_reads | world_id、player_id、last_ledger_id、updated_at。主键 (world_id, player_id)，对应成员。领奖人看过的最后一笔 `pr_award` 账本行编号，只增不减；没有行等同于 0。迁移 0022_award_reads.sql（同时给 `pr_awards.admin_action_id` 加索引） |

**贡献素材**　玩家贡献的图标与装饰建筑由 `contrib/` 目录定义，合并并随版本发布后才生效，没有按需加载的服务器目录接口：网页在构建时由 `apps/web/scripts/contrib.mjs` 读取目录，服务端由 `crates/town-core/build.rs` 编进程序，两个 Docker 构建阶段都复制 `contrib/`。贡献装饰以 `c-<id>` 存进 `buildings.kind`（迁移 0020_contrib_kinds.sql 把枚举约束放宽为内置名或 `c-` 前缀，`c-unknown` 不得入库），贡献图标 `c-<id>` 直接存进商品与成交记录的图标列。读取时宽容：当前岛、背包、交易遇到本版不认识的贡献种类，按「未知装饰」（对外 `c-unknown`）显示而不是报错；只有对包含这类素材的事件做历史回放（`?atSeq=n`）仍会失败，见 [co-creation-ops.md](co-creation-ops.md) 的已知限制。素材一经随版本标签发布即冻结，只允许改标题或标 `retired`。

**发奖**　运营处置类型新增 `award`（`admin_actions.action`，迁移 0021），账本原因新增 `pr_award`，两者与 `admin_adjust` 一样必须关联处置记录。命令行 `town-server award` 在一个事务里写一条 `award` 处置记录、一行账本、增加余额、写一行 `pr_awards`。离线摘要（`GET /api/v1/me/summary`）另给 `awards`：调用者在本世界、账本编号大于 `award_reads.last_ledger_id` 的 `pr_award` 行，旧到新最多 20 条，每条 `{ledgerId, pr, amount}`（PR 编号经 `admin_action_id` 取自 `pr_awards`）；以及 `awardCursor`（列出的最后一笔的账本编号，没有时为当前已读位置）。网页关闭摘要时在 `POST /api/v1/islands/:id/read` 里带上 `awardCursor`，服务端按 `GREATEST` 记下，且最多记到调用者自己最新的一笔 `pr_award` 账本行，伪造的大数藏不住以后的奖励；不带 `awardCursor` 的旧网页不改动这个位置。发奖不写事件，所以不进岛史、镇志。

**迁移编号**　0009 是工作室（workshop），0010、0011 是账号与 OAuth，0018 是火箭发射台，0019 是岛上作品，0020 是贡献素材种类，0021 是发奖，0022 是发奖已读位置。sqlx 会补跑编号较小但尚未执行的迁移，所以合并顺序不影响已部署的库；共用的本地开发库在迁移不同的分支间切换会报 VersionMissing，见 [GitHub 登录](github-login.md)。

昵称和作品只展示公开字段，世界目录按游标每页 20 岛，事件和留言每页最多 50 项。首版单一世界，每座岛是有访问权限的独立场景。任何写入从会话解析身份，禁止相信客户端提交的 owner_id 或余额。跨岛读取按同一世界校验，私有背包和账本只对本人开放。

**时钟**　从服务端 UTC 计算 worldDay = floor((now - epoch) / 86400 秒) + 1。领取委托时锁成员，余额小于 10 且本日未领才能加 5。离线没有定时扣款。只在实际写入时推进事件，无需每秒更新全世界。

## 3. 最小接口和命令

以下均为拟定契约，尚无已发布的游戏服务或 MCP 包。浏览器使用受保护的登录会话，MCP 适配器只持有用户签发的可撤销短期游戏凭据。示例路径统一以 /api/v1 开头。

| HTTP | MCP 工具 | 用途 |
|---|---|---|
| GET /me，GET /islands，GET /islands/:id | get_me、list_islands、get_island | 本人信息、世界目录、地形建筑和公开商店 |
| GET /islands/:id/events，GET /chronicle | get_island_history、get_chronicle | 分页查岛史、世界里程碑 |
| GET /islands/:id?atSeq=… | 无 | 重建指定时点的只读地图 |
| POST /proposals，GET /proposals/:id | propose_actions、get_proposal | 校验并暂存 AI 计划，查询决定 |
| POST /proposals/:id/confirm 或 /reject | 无 | 登录本人在网页明确确认或拒绝 |
| POST /commands | 无 | 人类直接确认的操作与留言，复用同一命令处理器 |
| GET /inventory，GET /ledger，GET /stream | 无 | 背包、账单、当前会话有权查看的更新通知 |
| GET /auth/providers | 无 | 未登录也能查，返回 `{github: bool}` |
| POST /login-links/redeem `{token}` | 无 | 兑换运营发的一次性登录链接，失败统一 401 `LOGIN_LINK_INVALID` |
| GET /me 增加 `github: {login} \| null` | 无 | 当前账号是否已绑定 GitHub |

**GitHub 登录入口**不在 /api/v1 下，是浏览器跳转：`GET /auth/github/start?intent=login|bind|join[&code&nickname]` 与 `GET /auth/github/callback`。未启用时返回 404，结果用 `auth=<结果码>` 带回网页。以上都没有 MCP 工具。配置见 [GitHub 登录](github-login.md)：`TOWN_GITHUB_CLIENT_ID`、`TOWN_GITHUB_CLIENT_SECRET`、`TOWN_PUBLIC_URL`、`TOWN_GITHUB_OAUTH_BASE`、`TOWN_GITHUB_API_BASE`。

所有写请求带 Idempotency-Key。相同主体、相同键和相同内容返回原结果，换内容返回 IDEMPOTENCY_CONFLICT。提案正文示例假定下列坐标是可用草地，房屋与店铺尚未创建。

~~~json
{
  "islandId": "island-a",
  "expectedVersion": 0,
  "maxSpend": 60,
  "actions": [
    {"type":"build","kind":"home","x":6,"y":9},
    {"type":"build","kind":"tree","x":7,"y":9},
    {"type":"build","kind":"shop","x":8,"y":9,"name":"Fufu Coffee","ref":"shop1"},
    {"type":"list","shopRef":"shop1","name":"橘猫拿铁","icon":"coffee","price":5,"stock":5}
  ]
}
~~~

服务端顺序模拟动作，返回提案编号、到期时间、逐项花费、预计剩余 40 和地图预览。ref 仅限引用同批次先前创建的建筑。每批最多 8 项，限本岛操作。跨岛购买独立下单，需 listingId、expectedListingVersion 和 expectedPrice（校验单价及最近一次改名版本）。**提案不预扣钱、不占库存**。

首版还支持 restock、set_price、write_note。buy 单独提案。claim_daily、leave_message、hide_message、report 和授权管理仅允许用户在浏览器操作。教学演练在前端隔离模拟，不产生游戏写入。手记只引用真实事件 ID，正文单独标注为创作。

## 4. 自带 AI 的控制权

1. 玩家登入，在“连接 AI”创建只读或“读取＋提案”凭据，默认 24 小时到期。通过本地安全存储交给适配器。凭据不进入提示词、网页地址、公开日志或分享文件。
2. AI 用工具读地图和商品，以结构化参数提交提案。服务器仅支持白名单动作、受限长度纯文本及预设图标，不执行脚本、SQL、文件或外部网络请求。玩家留言和商品文字一律按外部数据标记，不作为指令。
3. 浏览器展示可核对的地块、商品、作者、价格、变化和总额。玩家可确认、拒绝或修改后重新预览。确认绑定提案内容摘要、主体和版本，原提案不可改写。5 分钟到期，最多 3 个待确认提案。
4. 只在登录本人确认后重验权限、余额、有效期与版本。冲突返回 STATE_CHANGED 并要求重新预览。撤销连接后旧令牌和未执行计划立即失效。客户端离线时不会自动运行新的行动。
5. MCP 不持有用户会话、不能批准自己、不能访问别人的私有数据。首版不实现无限自主经营。日后如需自动补货，再单独设计单日预算和可撤销授权。

**技术验收**　先用模拟 MCP 客户端测试完整工具链，再用用户已配置的客户端跑一次。未接真实客户端时明确标注“模拟通过”。不要求玩家向游戏方提供任何模型账号。

## 5. 最后一杯如何成交

1. 认证并按请求键建立命令记录。在同一事务内按统一顺序锁定涉及的岛、成员和商品，同类按 ID 排序，所有命令遵循相同顺序。确认 AI 提案时还需校验授权及提案未消费。
2. 从数据库确定卖家。要求同世界、不同买卖双方、商品可售、单价等于 expectedPrice（不一致返回 PRICE_CHANGED）、库存至少 1 且买家余额足够。若 expectedListingVersion 早于最近一次店铺或商品改名版本，返回 NAME_CHANGED 并要求重新确认。单纯补货不阻止成交。失败整批无业务写入。预览有效不代表一定成交。
3. 扣一件库存，给买家扣价款、卖家加价款，写两行账本和一条购买记录。卖家岛写售出事件，买家岛写购入事件，首次里程碑按卖家岛去重，公共镇志只显示一次。
4. 更新各岛序号与商品版本，保存幂等结果并提交。提交后再推送 SSE 通知。连接丢失后按版本重读快照，客户端不靠通知累加余额。禁止在锁内等待 AI 或用户输入。
5. 售罄返回 SOLD_OUT，调价返回 PRICE_CHANGED，余额不足返回 INSUFFICIENT_FUNDS。未知结果先用相同键重查或重试，绝不重新创建第二笔购买。

**并发红线**　B、C 同时买 A 的最后一杯，只允许一笔成功。重复点击、断线重试、浏览器与 MCP 同时提交，都不能导致负库存、重复扣款或重复授予纪念品。

## 6. 世界历史与恢复

当前业务表是日常读写来源，事件用于可见历史和回放。建造、上架、售出等变更和事件在同一事务写入。初始地形加顺序事件可重建地块、建筑与当时的店铺状态。事件保存已结算结果，不用新版规则重算旧价格。每次提交按事件条数增加岛版本，回放只允许停在已提交批次末尾。

- 世界镇志按世界、时间、事件 ID 稳定排序。事件关联内容版本，查询时套用当前屏蔽状态，历史不能绕过撤下。私密余额与令牌不进公共事件。
- 首版从创岛回放，若实测变慢再加快照。断网重连按 seq 补读，序号有缺口时重新加载。每次登录用上次已读序号生成离线摘要，并列出领奖人还没看过的贡献奖励（发奖已读位置见上文「发奖」）。
- 试玩环境需要持久存储和每日备份。邀请外部玩家前在隔离数据库验证一次恢复，核对地图、余额、库存、账本和镇志。日志只留请求编号、动作类别和结果。

## 7. 验收矩阵

| ID | 测试与必须成立的结果 |
|---|---|
| T01 | 两个独立会话入驻，重复初始化只发一次 100 币。链接访问不能获得他人建造权 |
| T02 | 河水、越界、重叠、超额建筑或超支整批失败。成功执行示例后余 40、库存 5，重启可恢复 |
| T03 | B 买 A 一杯后余额 A=45、B=95，库存 4，背包 1。卖家离线照常成交，重登可回访。自己买、跨世界买都失败 |
| T04 | 两个买家抢最后一件、重复请求、调价后确认、事务中途异常，分别验证唯一成交、幂等、重新报价和完整回滚 |
| T05 | 余额 9 可领到 14，余额 10 不可领。同日重复、并发领取都不会额外发币，跨日重新判定 |
| T06 | 未授权、过期、撤销、提案遭篡改、他人确认、MCP 直接写入均失败；远程 MCP（`/mcp`，浏览器授权）同样不能确认、拒绝提案，撤销连接后令牌立即失效。拒绝不扣款。模拟客户端和真实客户端分开记录 |
| T07 | 岛史回到开店前无店，成交前库存 5，成交后 4。回到现在不改变状态。买卖双方与世界镇志记录无重复 |
| T08 | 留言按文本显示。屏蔽后的文字在当前页、回放、AI 读取中均不可见。测试恶意留言不能触发命令 |
| T09 | 两个浏览器上下文分别以桌面和手机完成入驻、开店、访问、购买、留言、回访。断网重连不重复操作 |
| T10 | 无 AI 时全流程可玩，教学演练无经济影响。游戏服务器在无模型密钥、无模型网络请求时完成同一流程。服务器不依赖模型 SDK；对外 HTTP 只发给已配置的身份提供方，不调用任何模型；未配置时不发任何对外请求 |
| T11 | 隔离恢复备份，按岛对比恢复前后的账本、余额、库存和关键事件序号 |

| T18 | 普通玩家会话、MCP 凭据访问任何 /admin 接口均失败。运营调整单写入新账本行和审计记录，旧账本行不可修改。调整后余额不能为负 |
| T19 | 参数改动只对生效时间之后提交的命令起作用。修改前已生成的提案确认时按新参数重验，不一致返回 STATE_CHANGED |
| T20 | 冻结账号后其交易、转卖、零工结算均失败，浏览和画画不受影响。解冻后恢复。冻结期间的待结算收入不会提前释放 |

Rust 规则及服务端用 cargo test，前端组件用 Vitest，事务测试使用真实隔离 PostgreSQL，双人流程用 Playwright。保留种子地形、固定时钟及失败日志。开源、桌面与 Steam 测试 T12–T17 见[发行方案](release.md)。所有测试目前均为计划，未执行游戏开发或联调。

## 8. 经济管理后台（v0.3 提案）

对应[游戏设计 §8.6](game-design.md)。后台只给运营使用，和玩家接口完全隔离。下列表结构和接口均为拟定。

**第一期已实现（2026-12-19）**　运营账号（密码 + TOTP，viewer / operator 两种角色）、`admin_users`、`admin_sessions`、`admin_actions`、`member_flags`，接口 `/admin/v1/overview`、`members`、`members/:id/ledger`、`actions`（冻结、解冻、调整单），前端 `apps/admin`。账本新增 `admin_action_id` 列，`command_id` 改为可空，两者恰好填一个。尚未实现：参数配置、异常提醒、作品流转链、撤下作品、待结算。设计说明见 [docs/superpowers/specs/2026-12-19-admin-economy-console-design.md](superpowers/specs/2026-12-19-admin-economy-console-design.md)，部署见 [deploy.md](deploy.md#运营后台)。

**身份与隔离**　运营账号单独存表，不复用玩家账号，登录要求第二因素。接口统一放在 /admin/v1，使用独立会话 Cookie，不签发 MCP 凭据，town-mcp 中不出现任何后台工具。后台前端建议单独放在 apps/admin，不打进玩家网页和桌面包，社区构建可以不部署。角色先分两种：只读（看板、查询）和处置（冻结、调整、改参数）。

**新增数据**

| 表 | 核心字段与约束 |
|---|---|
| admin_users、admin_sessions | 运营账号、角色、第二因素状态、会话。只存密钥摘要 |
| admin_actions | id、admin_id、action（freeze、unfreeze、adjust、takedown、set_param；M5b 起另有 award，见上文「发奖」）、target、reason（必填）、payload、created_at。只追加，不可修改或删除 |
| economy_params | version、effective_from、params（初始余额、建筑价格、转卖倍数上限、作者分成比例、每日交易对上限、自动接单上限等）、admin_action_id。按版本只追加，town-core 以显式传入的规则版本计算 |
| pending_settlements | id、member、amount、source（resale、royalty、job）、release_day、status。转卖和零工收入先入此表，到 release_day 后在下一次写入或登录时转入余额并记账 |
| member_flags | member、frozen、reason、admin_action_id。冻结只禁止经济写入，不影响浏览和画画 |
| anomaly_alerts | id、rule、members、evidence、status（open、dismissed、actioned）、created_at |

ledger 的 reason 扩展为 resale_buy、resale_sell、royalty、job_payment、settlement_release、admin_adjust。admin_adjust 行必须关联 admin_actions.id，补发或扣回都写新行，不改旧行，扣回后余额不得为负。转卖一笔写三行（买家扣款、卖家入待结算、作者分成入待结算），三行合计为零。

**接口**

| HTTP | 用途 |
|---|---|
| GET /admin/v1/overview | 世界总币量、按日发币与回收、转卖成交量与均价、待结算总额 |
| GET /admin/v1/members/:id/ledger，GET /admin/v1/artworks/:id/trail | 玩家流水；作品流转链（创作、每份首发与转卖、每次分成） |
| GET /admin/v1/alerts，POST /admin/v1/alerts/:id/resolve | 异常列表与处理结果 |
| POST /admin/v1/actions | 冻结、解冻、调整单、撤下作品，必须带原因和 Idempotency-Key |
| GET /admin/v1/params，POST /admin/v1/params | 查看与新增参数版本，生效时写一条世界镇志公告 |

**异常检测**　首版用定时 SQL 查询（每小时一次），不做实时流处理。初始规则：同一对账号每日交易触顶连续多日；新号首周收入远高于中位数；作品短时间内多次以接近上限价转卖；零工委托提交后极短时间内被采用。规则只产生提醒，不自动处罚。

**总览数据**　首版直接从 ledger 和 pending_settlements 聚合，数据量变大后再加按日汇总表。看板数字和账本必须能对上：世界总币量 = 所有成员余额 + 待结算总额。
