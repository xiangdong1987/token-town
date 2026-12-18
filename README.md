# Token Town · 开发交接

2026-12-18 · v0.2 设计包 · 尚未开始编码

**一句话**　每个人有一座自己的岛。你可以带自己的 AI 进来创造东西，其他玩家能来使用它们，发生过的事会留在共同的世界里。

| 阅读顺序 | 用途 |
|---|---|
| 1 · [游戏设计](docs/game-design.md) | 体验、核心循环、经济样例、世界历史和试玩标准 |
| 2 · [技术方案](docs/technical-design.md) | 权限、数据模型、接口、跨岛一致性和 T01–T11 验收 |
| 3 · [开源与 Steam](docs/release.md) | 许可提案、公开构建、桌面验证、发行边界 |
| 4 · 本页 | 给 Claude Code 的分阶段任务和交付要求 |

## 本地构建

当前处于 **M1**：一座岛。可以用邀请链接入驻、在地图上建住宅、种树、开店并上架第一款商品，岛史记录每一步，重启后数据保留。构建不需要 Steam 账号、SDK 或任何模型密钥。

**需要**　[just](https://github.com/casey/just)（`brew install just` 或 `cargo install just`；运行 `just` 列出全部命令）、[rustup](https://rustup.rs/)（`rust-toolchain.toml` 锁定 Rust 1.100.1，会自动安装）、Node.js 20、Docker（只用来跑本地 PostgreSQL）。

1. 启动数据库（只监听本机 55432 端口）：

   ```bash
   just db
   ```

2. 构建网页：

   ```bash
   just web
   ```

3. 生成两个本地测试身份的邀请链接，然后启动服务端（同时托管网页）：

   ```bash
   just invite 2
   just dev
   ```

   用第一个链接取昵称入驻，就能在 http://127.0.0.1:8080 建造开店。第二个身份请换一个浏览器、无痕窗口，或把链接里的 `127.0.0.1` 换成 `localhost`（两者的 cookie 互不相通），从「世界地图」去对方岛上参观。地图可按住拖动平移。

**检查**（与 CI 相同）：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
# 连真实 PostgreSQL 的 T01、T02（每个测试新建并在通过后删除一个 town_test_* 库）
TOWN_TEST_DATABASE_URL=postgres://town:town@127.0.0.1:55432/postgres cargo test --workspace --locked -- --include-ignored
cd apps/web && npm test && npm run build
```

`cargo test` 会把 Rust 里的动作、建筑、事件类型导出到 `apps/web/src/generated`，CI 会检查它与 Rust 一致。前端开发可用 `npm run dev`（http://127.0.0.1:5180，`/api` 转给 8080）。

| 环境变量 | 默认值 | 说明 |
|---|---|---|
| `TOWN_DATABASE_URL` | `postgres://town:town@127.0.0.1:55432/town` | 数据库 |
| `TOWN_ADDR` | `127.0.0.1:8080` | 监听地址 |
| `TOWN_WEB_DIR` | `apps/web/dist` | 网页构建产物 |
| `TOWN_MAP_SEED` | `20261218` | 世界地图种子，只在首次建世界时写入 |
| `TOWN_PUBLIC_URL` | `http://{TOWN_ADDR}` | 生成邀请链接用的地址 |

| 路径 | 说明 |
|---|---|
| `crates/town-core` | 纯规则：地形生成、建造与上架校验、整数经济、事件 |
| `crates/town-server` | 权威服务端：邀请、会话、命令幂等、事务、岛史；迁移在 `migrations/` |
| `apps/web` | Vue 3 + Phaser 3 网页，只发命令和渲染 |
| `assets/ASSETS.md` | 素材清单：建筑贴图与商品图标由 PixelLab（AI）生成，地形由代码绘制，UI 字体为 Fusion Pixel（OFL） |
| `CONTRIBUTING.md` | 贡献指南 |

UI 字体为 Fusion Pixel（SIL OFL 1.1），位于 `apps/web/public/fonts/fusion-pixel/`，详见 `assets/ASSETS.md`。

**许可**　代码采用 [MIT 许可证](LICENSE)，版权归 Token Town contributors。美术、字体等素材不适用 MIT，各自的来源与许可见 [assets/ASSETS.md](assets/ASSETS.md)。

## 决策记录

项目开源，以 Rust 为游戏底座，保留未来 Steam 发行路径。已经确定的方向是 C 模式，个人领地共享世界，玩家可创作并保留痕迹，通过 MCP 自带 AI，游戏服务不代付模型推理。原来的创业经营模拟作为首家小店的体验参考。首版不沿用单人破产倒计时。

为了让两名玩家尽快完成一次真实互动，建议采用独立岛场景、同世界目录、邀请制、浏览器确认 AI 行动，先跑通最小交易，再增加自由创作。除 Rust 底座外的框架选型、许可证、地图、金额和试玩指标均为可修订提案。在线被动售货和 AI 自主经营分别处理。

## 实施顺序

每阶段在前一阶段可验收后开始。Codex 负责任务拆分、检查差异、复测和反馈。Claude Code 在指定独立仓库完成单阶段实现。产品负责人决定玩法变更及是否对外发布。

| 阶段 | 交付物 | 过关条件 |
|---|---|---|
| M0 · 开源构建 | Rust Cargo workspace、基础素材、构建说明及 CI | T12，公开构建不要求 Steam 账号、SDK 或模型密钥 |
| M1 · 一座岛 | 本地启动、邀请入驻、地图、建设、开店与存档，优先使用原创占位图 | T01、T02。空库初始化一次后重启不丢岛 |
| D1 · 桌面可行性 | M1 后在 Windows 做桌面小样，记录性能和兼容性 | T13。问题仅阻塞桌面选型，网页可继续 |
| M2 · 第一笔生意 | 互访、背包、结算、补货、调价、每日委托、演练 | T03–T05。两个会话复现 45 / 95 / 4 的结果 |
| M3 · 留下痕迹 | 镇志、离线摘要、手记、签名簿、举报屏蔽、节点回放、重连 | T07–T09。能从纪念品回访并查首笔成交 |
| M4 · 自带 AI | 本地 MCP 适配器、凭据管理、方案预览和批准、撤销、连接说明 | T06、T10，补测 T08。AI 提案和手动操作结果一致 |
| M5 · 邀请试玩准备 | 像素美术、移动端、故障恢复、玩法观察表 | T01–T12 回归，复查 D1 结论。提供双人演示，不自动部署或邀请外部人员 |

Steam 接入和发行另立里程碑，见第三份文档 T14–T16。

从 M1 就要写入关键事件，避免 M3 追补历史。每阶段先写可复现的失败测试，再实现，交付启动步骤、修改清单、测试结果、画面证据和已知限制。不得把模拟结果算作真人试玩。

## 未来启动 Claude Code 的首个任务

以下为待执行的任务文本。放入独立项目根目录后使用。

> 阅读 README.md、docs 下三份方案和目标仓库规范。只做 M0。确认当前是独立的 Token Town 仓库，检查 Rust 工具链、现有改动和依赖。用 Cargo workspace 起步，先建独立的 town-core 和最小 town-server，添加一条可重复运行的规则测试。准备无 Steam 依赖的本地构建说明、贡献指南和 CI。未确定的授权保留为提案，不填虚构版权人。完成 T12 并报告实际命令和结果。不创建公开远端、不接入真实平台、不部署、不推送。完成后停在 M0。

**第二个任务，M0 验收后再交付**

> 只实现 M1。游戏逻辑放 Rust，浏览器只发命令和渲染。使用固定地图种子和两个本地测试身份，先验证入驻幂等、地块归属、占地冲突、余额和持久化。实现从空岛到 Fufu Coffee 首次上架的浏览器流程，保留命令和事件记录。完成 T01、T02，报告复现命令和实际结果。不要接模型、不要接支付、不要使用生产资源、不要发布或推送。完成后停在 M1 交付点。

## 首次演示脚本

1. A 建屋、种树并开店。指出 60 币总成本，展示岛史和剩余 40。
2. A 离线，B 从访问链接进入，只花 5 币买 1 杯。打开背包并留言。
3. A 重登，从首笔成交回访 B。时间轴从空岛切到库存 5，再切到 4。
4. 新建独立测试世界，用玩家自带 AI 重做第 1 步。先拒绝一次，核对无变化，再确认新方案。展示撤销授权后不能继续提案。

## 后续选题

首轮复盘只回答三个问题。玩家想创造什么？别人为什么来？第二天为什么回来？根据观察再决定优先做 NPC、事件创作、好友共建或可限额的 AI 自主行动。
