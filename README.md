# Token Town · 开发交接

2026-12-21 · v0.2 设计包 · M5b 已发布（最新版本 v0.7.2），下一阶段 M6，规格待写

**一句话**　每个人有一座自己的岛。你可以带自己的 AI 进来创造东西，其他玩家能来使用它们，发生过的事会留在共同的世界里。

[![Token Town 介绍视频：给你一座像素岛，你会先建什么？](https://img.youtube.com/vi/OKRp9oj2Jwc/maxresdefault.jpg)](https://www.youtube.com/watch?v=OKRp9oj2Jwc)

▶ [在 YouTube 上看介绍视频](https://www.youtube.com/watch?v=OKRp9oj2Jwc)

| 阅读顺序 | 用途 |
|---|---|
| 1 · [游戏设计](docs/game-design.md) | 体验、核心循环、经济样例、世界历史和试玩标准 |
| 2 · [技术方案](docs/technical-design.md) | 权限、数据模型、接口、跨岛一致性和 T01–T11 验收 |
| 3 · [开源与 Steam](docs/release.md) | 许可提案、公开构建、桌面验证、发行边界 |
| 4 · 本页 | 给 Claude Code 的分阶段任务和交付要求 |

## 本地构建

**M5b** 共建地基已随 v0.6.0 发布，第一件玩家贡献的装饰（圣诞树）已随 v0.7.2 上线；下一阶段 M6（生存与任务）的规格还没写。在 M5a（账号）之上，玩家可以用 AI 画图工具贡献像素图标和装饰建筑（规范见 [contrib/README.md](contrib/README.md)），PR 合并并随版本发布后出现在游戏里并署名，维护者用 `town-server award` 给合并 PR 的作者发奖励，详见 [docs/co-creation-ops.md](docs/co-creation-ops.md)。M5a 已完成：玩家可以在网页绑定 GitHub，之后在任何浏览器点「用 GitHub 登录」回到自己的岛；新玩家可以「用 GitHub 入驻」（仍需邀请码）；没绑定的玩家由运营用 `just login-link <玩家 id>` 发一次性登录链接（15 分钟有效，只能用一次）。服务器没配置 GitHub 时看不到任何 GitHub 入口，其余照常可玩。游戏服务器仍不调用任何模型。构建不需要 Steam 账号、SDK 或任何模型密钥。

**需要**　[just](https://github.com/casey/just)（`brew install just` 或 `cargo install just`；运行 `just` 列出全部命令）、[rustup](https://rustup.rs/)（`rust-toolchain.toml` 锁定 Rust 1.100.1，会自动安装）、Node.js 20、Docker（只用来跑本地 PostgreSQL）。

1. 启动数据库（只监听本机 55432 端口）：

   ```bash
   just db
   ```

2. 生成两个本地测试身份的邀请链接，然后启动服务端（同时托管网页）：

   ```bash
   just invite 2
   just dev
   ```

   `just dev` 会先构建网页再启动服务端。用第一个链接取昵称入驻，就能在 http://127.0.0.1:8080 建造开店。第二个身份请换一个浏览器、无痕窗口，或把链接里的 `127.0.0.1` 换成 `localhost`（两者的 cookie 互不相通），从「世界地图」去对方岛上参观并购买商品。想复现 M2 的结果：店主 A 上架后，B 买一件，最终 A=45、B=95、库存 4。地图可按住拖动平移。

   M3 的痕迹：在对方的店铺签名簿里留言、在自己的岛史里给事件写手记、翻看镇志、在岛史里点节点回放；一方操作后另一方的页面会自动刷新。
3. 运营屏蔽（可选）：用内容编号隐藏或恢复一条留言/手记。编号可在接口返回里找到，例如 `GET /api/v1/islands/{id}/guestbook` 的每项 `id`，或岛史接口事件里的 `content.id`。

   ```bash
   just moderate hide <内容编号>
   just moderate show <内容编号>   # 只恢复被运营屏蔽的内容，岛主自己隐藏的不受影响
   ```

4. M4 · 自带 AI：用自己的 AI 客户端（如 Claude Code）读取世界、为你提出建造或购买方案，你在网页上确认后才执行。推荐远程连接：在 Claude Code 里运行 `claude mcp add --transport http town <站点>/mcp`，再在浏览器里点「允许」；也可以用本地适配器 `town-mcp`（`just mcp-build` 构建，凭据存在系统钥匙串）。游戏服务器不调用任何模型。连接、授权与撤销见 [连接你自己的 AI](docs/connect-ai.md)。

   **岛上奇观**（默认关闭，启动服务时设置 `TOWN_WONDERS=1` 才接受新的）：对你的 AI 说「在我的岛上造一座长城」，它会自己画一件占很多格的大作品提交上来，在你的岛上以半透明预览，你确认后建成，没登录的访客也能看到。被举报或被运营下架的奇观会隐藏。画布要求和规则见[设计文档](docs/superpowers/specs/2026-12-23-island-wonders-design.md)，上线步骤见[部署](docs/deploy.md)。

5. 找回登录 / GitHub 登录（可选）：注册 OAuth App、配置环境变量、运营发登录链接见 [GitHub 登录与找回](docs/github-login.md)。

   ```bash
   just login-link 3   # 为玩家 3 生成一次性登录链接
   ```

**检查**（与 CI 相同）：

```bash
just check
just db && just test-db   # 连真实 PostgreSQL 的测试
```

只有推送新的正式版本标签（如 `v0.1.1`）才会启动 CI 和镜像发布。Rust 检查覆盖 Ubuntu、Windows、macOS。分支推送、PR 和单独发布 Release 都不会触发工作流。发版前请在本地运行 `just check` 和 `just test-db`。详见[发版与回滚](docs/deploy.md#发版与回滚)。

`cargo test` 会把 Rust 里的动作、建筑、事件类型导出到 `apps/web/src/generated`，CI 会检查它与 Rust 一致。前端开发可用 `just web-dev`（http://127.0.0.1:5180，`/api` 转给 8080）。

| 环境变量 | 默认值 | 说明 |
|---|---|---|
| `TOWN_DATABASE_URL` | `postgres://town:town@127.0.0.1:55432/town` | 数据库 |
| `TOWN_ADDR` | `127.0.0.1:8080` | 监听地址 |
| `TOWN_WEB_DIR` | `apps/web/dist` | 网页构建产物 |
| `TOWN_MAP_SEED` | `20261218` | 世界地图种子，只在首次建世界时写入 |
| `TOWN_PUBLIC_URL` | `http://{TOWN_ADDR}` | 生成邀请链接和 GitHub 回调地址用的地址 |
| `TOWN_WONDERS` | 关闭 | 设为 `1` 才接受新的奇观提案；打开后不要退回没有奇观的旧版本，见 [部署](docs/deploy.md) |
| `TOWN_GITHUB_CLIENT_ID`、`TOWN_GITHUB_CLIENT_SECRET` | 无 | GitHub 登录，两个都设了才启用，见 [GitHub 登录与找回](docs/github-login.md) |

部署到自己的服务器（数据库与服务两个独立的 Compose 栈，Caddy 自动 HTTPS；邀请、升级、备份恢复）见 [部署](docs/deploy.md)。

| 路径 | 说明 |
|---|---|
| `crates/town-core` | 纯规则：地形生成、建造与上架校验、整数经济、事件 |
| `crates/town-server` | 权威服务端：邀请、会话、命令幂等、事务、岛史；迁移在 `migrations/` |
| `crates/town-mcp` | 本地 MCP 适配器：让玩家自己的 AI 客户端读取世界、提交待确认的提案（见 [docs/connect-ai.md](docs/connect-ai.md)） |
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
| M5a · 账号（已完成） | GitHub 登录、绑定、用 GitHub 入驻、运营一次性登录链接 | m5a.rs 集成测试加浏览器找回验证；真实 GitHub 往返由作者注册 OAuth App 后验收 |
| M5b · 共建地基（v0.6.0 已发布） | 素材规范、提示词与校验模块、PR 自动检查、命令行发奖 `town-server award` 与审计，发版前的素材冻结检查 | 原 M5 的 T01–T12 回归、复查 D1、双人演示并入这里的过关条件；像素美术、移动端、故障恢复、玩法观察表移到 M5b / M6。m5b 集成测试加浏览器署名验证，首件贡献素材已走通 PR 检查与发版冻结检查；外部 fork 的 PR 检查和真实发奖往返待作者验收 |
| M6 · 生存与任务（下一阶段） | 角色三状态、食物商店、官方任务与每日上限、经济面板 | 见共建方案 §11，规格另写 |
| M7 · 玩家新玩法 | 事件与玩法的扩展接口（碰不到账本）、软奖励、AI 初审流水线 | 见共建方案 §11，规格另写 |
| M8 · Steam | 接入与发行 | 见 [开源与 Steam](docs/release.md) |

M5 起的路线按[共建方案](docs/superpowers/specs/2026-12-19-co-creation-design.md)调整（§10–§11）。Steam 接入和发行见第三份文档 T14–T16。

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
