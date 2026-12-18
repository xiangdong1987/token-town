# M2「第一笔生意」Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让访客能真的买走一杯咖啡（余额、库存、背包、账本都对得上），店主能补货、调价，余额见底能领每日委托，没有朋友时能演练；并加上统一命令的 justfile。

**Architecture:** 规则放 town-core 纯函数（可单测），town-server 在单事务内按固定顺序加锁执行并写账本与双方岛史，网页只发命令、按服务端结果重读。补货 / 调价是 `apply` 批次的新动作；购买与领委托是新的命令类型；背包是新的只读接口。

**Tech Stack:** Rust（town-core、town-server：Axum + SQLx + PostgreSQL）、Vue 3 + Phaser 3、Vitest、just。

**Spec:** `docs/superpowers/specs/2026-12-18-m2-first-sale-design.md`；上位文档 `docs/game-design.md`、`docs/technical-design.md`。

## Global Constraints

- 金额一律整数游戏币；每次购买 1 件；单价 1–20；每次补货 1–10 件、每件 1 币；总库存上限 20。
- 每日委托：余额 < 10 且本世界日未领时 +5；世界日 = floor((now − epoch) / 86400) + 1。
- 加锁顺序（所有命令一致）：岛（id 升序）→ 成员（玩家 id 升序）→ 商品。禁止在锁内等待外部输入。
- 购买校验顺序：同世界 → 不能买自己（CANNOT_BUY_OWN）→ 有在售商品（LISTING_NOT_FOUND）→ 单价等于 expectedPrice（PRICE_CHANGED）→ 库存 ≥ 1（SOLD_OUT）→ 余额足够（INSUFFICIENT_FUNDS）。价格未变时商品版本不同不阻止成交。
- 所有写请求带 Idempotency-Key；业务失败整批回滚、不留命令记录；未知结果用同一键重试绝不产生第二笔购买。
- 账本：购买两行（买家 `purchase` −价、卖家 `sale` +价）；委托一行 `daily`；建造 / 补货沿用 `build`。
- 浏览器不做规则判断、不在本地累加余额；演练不发任何写请求。
- 现有测试保持通过；`just check` 与带库测试 `just test-db` 通过。
- 新文案用中文；界面沿用暖木牌像素风（`pixel-box`、`btn` 等现有样式）。

## Review Focus

- 两人同时抢最后一件：只能成交一笔，另一人得到 SOLD_OUT，库存不为负（Task 3 测试）。
- 网络断开后用同一幂等键重试购买：只扣一次款、只有一件纪念品（Task 3 测试）。
- 店主调价后访客用旧价确认：PRICE_CHANGED，界面保留上下文让玩家按新价重新确认（Task 3 测试 + Task 4 浏览器）。
- 同一世界日重复或并发领委托：只发一次 5 币（Task 2 测试）。
- 演练不改变任何余额、库存、岛史（Task 4：演练过程中网络请求里没有写请求）。

---

### Task 0: justfile

**Files:**
- Create: `justfile`
- Modify: `README.md`（本地构建一节改用 just 命令）、`CONTRIBUTING.md`（提交前检查改为 `just check`）、`.github/workflows/ci.yml`（用 `taiki-e/install-action@v2` 安装 just 后调用 recipe）

**Interfaces:**
- Produces（recipe 名，后续任务与 CI 都用）：`check`（fmt --check、clippy -D warnings、cargo test、web test + build）、`fmt`、`test-db`（带 PostgreSQL 的全部测试，默认 `TOWN_TEST_DATABASE_URL=postgres://town:town@127.0.0.1:55432/postgres`，可被环境变量覆盖）、`db`（docker compose up -d）、`web`（npm ci + build）、`dev`（构建网页后启动服务端）、`web-dev`（vite 开发服务器）、`invite n="2"`（生成邀请链接）。默认 recipe 列出全部命令。
- justfile 顶部把 `$HOME/.cargo/bin` 与 `/opt/homebrew/opt/rustup/bin` 加到 PATH 前面（目录不存在时无害），并注明原因。

- [ ] **Step 1:** 写 justfile；`just --list` 列出上述 recipe。
- [ ] **Step 2:** 运行 `just check` 与 `just test-db`，全部通过。
- [ ] **Step 3:** README / CONTRIBUTING 改用 just；CI 三个 job 改为安装 just 后调用对应 recipe（rust 矩阵跑 fmt/clippy/test 对应的 recipe 或等价拆分，rust-db 跑 `just test-db`，web 跑 web 测试与构建）。
- [ ] **Step 4: Commit** `chore: 新增 justfile 统一构建与测试命令`

### Task 1: 规则（town-core）

**Files:**
- Modify: `crates/town-core/src/lib.rs`、`crates/town-core/src/island.rs`
- Create: `crates/town-core/src/trade.rs`（购买与委托规则）

**Interfaces:**
- Produces 常量：`STOCK_CAP: u32 = 20`、`DAILY_GRANT: u32 = 5`、`DAILY_THRESHOLD: u32 = 10`。
- Produces `Action::Restock { stock: u32 }`（JSON `{"type":"restock","stock":n}`）与 `Action::SetPrice { price: u32 }`（`{"type":"set_price","price":n}`），作用于本岛已上架商品。
- Produces `RuleError` 新变体与错误码：`ListingNotFound`→`LISTING_NOT_FOUND`、`StockCapExceeded { total: u32 }`→`STOCK_CAP_EXCEEDED`、`CannotBuyOwn`→`CANNOT_BUY_OWN`、`PriceChanged { expected: u32, actual: u32 }`→`PRICE_CHANGED`、`SoldOut`→`SOLD_OUT`、`DailyNotEligible`→`DAILY_NOT_ELIGIBLE`、`DailyAlreadyClaimed`→`DAILY_ALREADY_CLAIMED`（均带中文 Display）。
- Produces `EventPayload` 新变体：`Restocked { added: u32, stock: u32 }`、`PriceChanged { from: u32, to: u32 }`、`Sold { purchase_id: i64, buyer: String, name: String, price: u32 }`、`Bought { purchase_id: i64, seller: String, shop: String, name: String, price: u32 }`；`kind()` 分别为 `restocked`、`price_changed`、`sold`、`bought`；`purchase_id` 在 TS 中为 `number`（`#[ts(type = "number")]`）。
- Produces `pub fn check_purchase(listing: Option<&Listing>, buyer_balance: u32, expected_price: u32, is_own_shop: bool) -> Result<u32, RuleError>`（返回成交单价，按 Global Constraints 的校验顺序）。
- Produces `pub fn claim_daily(balance: u32, last_claim_day: Option<i64>, today: i64) -> Result<u32, RuleError>`（返回领取后余额）。

- [ ] **Step 1: 写失败测试**：
  - 上架后 `restock 5` 花 5 币、库存 5→10；库存 18 时 `restock 3` → `STOCK_CAP_EXCEEDED`；无商品时 restock / set_price → `LISTING_NOT_FOUND`；`set_price 21` → `INVALID_PRICE`；`set_price 8` 不花钱、事件 `price_changed {from:5,to:8}`。
  - `check_purchase(Some(价5库存5), 100, 5, false) == Ok(5)`；自买 → `CANNOT_BUY_OWN`；`None` → `LISTING_NOT_FOUND`；expected 4 → `PRICE_CHANGED`；库存 0 → `SOLD_OUT`；余额 4 → `INSUFFICIENT_FUNDS`；同时自买且售罄时返回 `CANNOT_BUY_OWN`（顺序）。
  - `claim_daily(9, None, 1) == Ok(14)`；`claim_daily(10, None, 1)` → `DAILY_NOT_ELIGIBLE`；`claim_daily(9, Some(1), 1)` → `DAILY_ALREADY_CLAIMED`；`claim_daily(9, Some(1), 2) == Ok(14)`。
  - 新动作的 JSON 能从契约格式解析。
- [ ] **Step 2:** `cargo test -p town-core` 预期 FAIL。
- [ ] **Step 3:** 实现；`cargo test` 会把新类型导出到 `apps/web/src/generated`（一并提交）。
- [ ] **Step 4:** `just check` 通过。
- [ ] **Step 5: Commit** `feat(core): 补货、调价、购买与每日委托规则`

### Task 2: 补货、调价、每日委托（服务端）与 T05

**Files:**
- Modify: `crates/town-server/src/commands.rs`、`crates/town-server/src/api.rs`
- Create: `crates/town-server/tests/m2.rs`（与 `tests/m1.rs` 相同的建库 / 清库辅助，可抽到 `tests/common/mod.rs` 共用）

**Interfaces:**
- Consumes: Task 1 的 `Action::Restock`、`Action::SetPrice`、`claim_daily`、`DAILY_*`。
- Produces: `apply` 支持 restock / set_price：在已锁的岛之后锁商品行，更新 `stock` / `price`，`listings.version` 加 1，写 `restocked` / `price_changed` 事件；补货花费记 `build` 账本。
- Produces 命令 `{"type":"claim_daily"}`：锁成员行，按世界日判定，写 `daily` 账本行并更新 `last_claim_day`；返回 `{ "balance": n }`。
- Produces `/api/v1/me` 的 `member.dailyClaimable: bool`（服务端用 `claim_daily` 规则判定，前端只用来显示按钮）。
- Produces 岛屿接口的 `shop` 增加 `listingId: i64 | null` 与 `listingVersion: i64 | null`。

- [ ] **Step 1: 写失败测试**（`tests/m2.rs`，`#[ignore = "需要 PostgreSQL"]`）`t05_daily_claim`：把成员余额设为 9 → 领取后 14；再领 → `DAILY_ALREADY_CLAIMED`；余额设为 10 的另一成员 → `DAILY_NOT_ELIGIBLE`；余额 9 的成员 6 个并发领取（不同幂等键）→ 只有一次成功、余额 14、`daily` 账本 1 行；把 `worlds.epoch` 往前拨一天后余额设 9 → 可再领。
- [ ] **Step 2: 写失败测试** `restock_and_set_price`：示例开店后 restock 5 → 余额 35、库存 10、商品版本 +1；set_price 8 → 价格 8、余额不变；库存 18 再 restock 3 → 422 `STOCK_CAP_EXCEEDED` 且无变化；访客对他人岛 restock → 403。
- [ ] **Step 3:** `just test-db` 预期 FAIL；实现；再跑通过。
- [ ] **Step 4:** `just check` 通过。
- [ ] **Step 5: Commit** `feat(server): 补货、调价与每日委托`

### Task 3: 购买与背包（服务端）与 T03、T04

**Files:**
- Create: `crates/town-server/migrations/0002_purchases.sql`（Task 2 不需要迁移：`memberships.last_claim_day` 在 0001 已存在；迁移文件一经提交不再修改）
- Modify: `crates/town-server/src/commands.rs`、`crates/town-server/src/api.rs`
- Modify: `crates/town-server/tests/m2.rs`

**Interfaces:**
- Consumes: Task 1 的 `check_purchase`、`EventPayload::{Sold, Bought}`；Task 2 的 `listingId` / `listingVersion`。
- Produces 表 `purchases`：`id`、`world_id`、`command_id`、`buyer_id`、`seller_id`、`listing_id`、`seller_island_id`、`unit_price`、`shop_name`、`product_name`、`icon`、`created_at`（成交时的快照，后续改价改名不影响）。
- Produces 命令 `{"type":"buy","listingId":n,"expectedListingVersion":n,"expectedPrice":n}`：按 Global Constraints 的加锁顺序与校验顺序执行；扣库存 1、写两行账本、一条购买记录、卖家岛 `sold` 事件与买家岛 `bought` 事件（同一 purchase_id），两岛版本各自递增，商品版本 +1；返回 `{ "balance": n, "purchaseId": n, "stock": n }`。跨世界或不存在的商品 → 404 `LISTING_NOT_FOUND`。
- Produces `GET /api/v1/inventory` → `{ "items": [{ "purchaseId", "shopName", "productName", "icon", "price", "sellerNickname", "sellerIslandId", "boughtAt" }] }`，只返回本人的，按时间倒序，最多 50 条。

- [ ] **Step 1: 写失败测试** `t03_first_sale`：A 按示例开店（余 40、库存 5）；A 退出不再操作（离线）；B 购买 → A=45、B=95、库存 4、B 背包 1 件且快照为「Fufu Coffee / 橘猫拿铁 / 5 币 / 卖家 A / A 的岛 id」；A 岛史末尾 `sold`、B 岛史末尾 `bought`，两者 purchase_id 相同；A 自买 → `CANNOT_BUY_OWN`；账本合计 A+B = 140。
- [ ] **Step 2: 写失败测试** `t04_contention_and_recovery`：
  - 库存调到 1，B、C 并发购买 → 恰好一个 200、一个 `SOLD_OUT`，库存 0，纪念品总数 1；
  - B 同一幂等键重复提交 → 返回相同结果，只扣一次、背包不增加；
  - A 调价到 7 后 B 用 expectedPrice 5 购买 → `PRICE_CHANGED`，无变化；
  - 中途异常：测试里临时给 `events` 加约束拒绝 `type='bought'`，购买 → 500，余额 / 库存 / 购买记录均未变化；去掉约束后用同一幂等键重试 → 成功且只有一笔。
- [ ] **Step 3:** `just test-db` 预期 FAIL；实现；连跑三次通过。
- [ ] **Step 4:** `just check` 通过。
- [ ] **Step 5: Commit** `feat(server): 跨岛购买与背包`

### Task 4: 网页（购买、补货调价、委托、背包、演练）

**Files:**
- Modify: `apps/web/src/api.ts`、`apps/web/src/events.ts`、`apps/web/src/components/IslandView.vue`
- Create（按需）: `apps/web/src/components/BuyDialog.vue`、`apps/web/src/components/InventoryPanel.vue`、`apps/web/src/rehearsal.ts` + `rehearsal.test.ts`

**Interfaces:**
- Consumes: Task 2/3 的命令、`dailyClaimable`、`listingId` / `listingVersion`、`/inventory`。
- Produces `api.buy(key, listingId, expectedListingVersion, expectedPrice)`、`api.claimDaily(key)`、`api.inventory()`；`describeEvent` 覆盖新事件。
- Produces `rehearse(listing): RehearsalStep[]`（纯函数，生成演练步骤文本，如「教学客人走到柜台 → 看到 橘猫拿铁 5 币 → 确认购买（演练，不扣库存、不入账）」），有单测；演练 UI 只用它的输出，不调用任何写接口。

- [ ] **Step 1:** 访客店铺卡「购买」→ 确认框（卖家、商品图标与名称、单价、数量 1、总价、购买后余额以服务端结果为准）；确认时生成幂等键并保留到成功或用户关闭；PRICE_CHANGED / SOLD_OUT / INSUFFICIENT_FUNDS 时保留确认框并显示原因，PRICE_CHANGED 刷新岛屿数据后让玩家按新价再确认；网络错误时提示可再次点击（同一键）。
- [ ] **Step 2:** 店主店铺卡「补货」（1–10 件，预览花费后确认）与「调价」（1–20），都走 `apply` 批次与现有预览。
- [ ] **Step 3:** 金币牌在 `dailyClaimable` 为真时显示「领委托 +5」。
- [ ] **Step 4:** 工具栏「背包」启用，面板列出纪念品（图标、商品、店名、单价、卖家、时间），点击回访卖家的岛。
- [ ] **Step 5:** 店主店铺卡「演练」按钮：用 `rehearse` 的步骤展示一次带「演练」角标的购买流程；单测覆盖 `rehearse` 输出含「演练」且不含金额变化描述。
- [ ] **Step 6:** `just check` 通过；控制者在浏览器里用两个身份复现 45 / 95 / 4，并检查演练期间没有写请求。
- [ ] **Step 7: Commit** `feat(web): 购买、补货调价、每日委托、背包与演练`
