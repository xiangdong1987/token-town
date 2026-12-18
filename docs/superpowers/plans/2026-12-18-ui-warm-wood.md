# 暖木牌界面改版 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 M1 网页改成草图 A「暖木牌」像素风：地图铺满、整数倍放大的像素地形与建筑、浮动像素面板，并接入 PixelLab 免费额度生成的建筑与图标素材。

**Architecture:** 地图世界坐标改为 16×8 等距格，Phaser 用 `Scale.RESIZE` 铺满舞台、相机按整数倍缩放（`pixelArt` + `roundPixels`），地形用代码按草图画法绘制。界面层（Vue）全部改为浮在地图上的绝对定位像素面板，配色取草图 `.theme-a`。建筑优先用 PixelLab 生成的 PNG（放在 `apps/web/public/assets/`），缺图时回退到代码绘制。服务端只新增 `worldDay` 一个只读字段。

**Tech Stack:** Vue 3、Phaser 3.90、Vite 6、Vitest；Rust town-core / town-server；PixelLab MCP（免费额度）。

**Spec:** `docs/superpowers/specs/2026-12-18-ui-warm-wood-design.md`；视觉基准 `docs/design/ui-mockup-v1.html` 的 A 版。

## Global Constraints

- 只用 PixelLab 免费额度：本次 ≤ 30 次生成；每批生成前报「生成什么、几次、累计几次」；累计到 30 次停下来问用户。
- 素材只在开发时生成，运行时不调用任何生成接口。
- 每张素材登记到 `assets/ASSETS.md`：文件、来源（PixelLab + 接口名）、提示词、日期、许可（生成物归用户，可商用，不得用于训练模型）、标注「AI 生成」。
- 下载字体等外部文件前，先向用户说明文件名、来源、大小并取得同意；许可必须可再分发（如 SIL OFL）。
- 浏览器不做规则判断：可建提示只用于显示，花费与合法性仍以服务端预览为准。
- 配色（草图 `.theme-a`）：描边 `#3b2414`、面板 `#f3e2c0`、高光 `#fff6df`、暗面 `#d9bf8f`、按钮 `#b5532f`、按钮暗面 `#8a3a1e`、强调 `#e08a2c`、格子 `#ead3a4` / `#c9a36a`。
- T01、T02、现有 Rust 与 Vitest 测试保持通过；`cargo fmt`、`clippy -D warnings`、`npm run build` 通过。

## Review Focus

- 窗口缩放：拖动改变窗口大小后，地图要重新铺满、缩放仍为整数倍，点击格子仍然对准（Task 1 的 `fitZoom` 测试 + Task 5 浏览器检查）。
- 窄屏（≤ 860px）：建造面板不能挡住整张地图，要能收起（Task 3 浏览器检查）。
- 素材缺失或加载失败：建筑回退到代码绘制，不出现黑块或报错（Task 4 测试 `spriteKeyFor` 回退）。
- 长店名（24 个字）在地图店名牌和面板里不溢出（Task 3 浏览器检查）。
- 访客视角：没有建造面板和悬停框，工具栏「建造」换成「回家」（Task 3 浏览器检查）。

---

### Task 1: 像素地形渲染与整数缩放

**Files:**
- Modify: `apps/web/src/iso.ts`（TILE_W=16、TILE_H=8，ORIGIN_X=MAP_SIZE*TILE_W/2，ORIGIN_Y=8）
- Create: `apps/web/src/terrainArt.ts`（地形绘制，草图里的画法：沙滩、土坡、草丛、小花、河面亮纹、海面闪光）
- Create: `apps/web/src/terrainArt.test.ts`
- Modify: `apps/web/src/IslandScene.ts`、`apps/web/src/components/IslandMap.vue`
- Test: `apps/web/src/iso.test.ts`（保留现有两个测试）

**Interfaces:**
- Produces: `fitZoom(viewW: number, viewH: number): number` —— 让整座岛（世界宽 `MAP_SIZE*TILE_W`、高 `MAP_SIZE*TILE_H + 24`）放进视口的最大整数倍，最小 1，最大 4。
- Produces: `isBeach(terrain: string[], x: number, y: number): boolean` —— 草地且上下左右任一邻格是海（`~`）时为真；只用于绘制。
- Produces: `IslandScene.setView(view: SceneView)`（`SceneView` 字段不变）。

- [ ] **Step 1: 写失败测试** `terrainArt.test.ts`：
  `fitZoom(1280, 800) === 2`、`fitZoom(1920, 1080) === 3`、`fitZoom(375, 600) === 1`、`fitZoom(5000, 5000) === 4`；
  `isBeach(['~~~', '~..', '~..'], 1, 1) === true`、`isBeach(['...', '...', '...'], 1, 1) === false`、`isBeach(['~=~', '~=~', '~~~'], 1, 1) === false`（河不是沙滩）。
- [ ] **Step 2:** `cd apps/web && npm test`，预期 FAIL：找不到 `./terrainArt`。
- [ ] **Step 3:** 实现 `fitZoom`、`isBeach` 和地形绘制函数 `drawTerrain(g: Phaser.GameObjects.Graphics, terrain: string[], t: number)`，逐像素行画菱形（每行宽度 `(row+1)*4` 到 `(TH-row)*4`）。
- [ ] **Step 4:** 改 `IslandScene`：`Scale.RESIZE` 铺满父容器，`resize` 事件里 `setZoom(fitZoom(w, h))` 并 `centerOn` 岛心；建筑先沿用代码绘制（按草图的 16 像素版 `drawHome/drawTree/drawShop`）；悬停框改为 1 像素白色实线（可建）/ 虚线加叉（不可建）。
- [ ] **Step 5:** `npm test` 全部通过；`npm run build` 通过。
- [ ] **Step 6: Commit** `feat(web): 像素地形与整数倍缩放`

### Task 2: 世界日（服务端只读字段）

**Files:**
- Modify: `crates/town-core/src/lib.rs`（新增 `world_day`）
- Modify: `crates/town-server/src/api.rs`（`GET /api/v1/me` 返回 `worldDay`）
- Modify: `crates/town-server/tests/m1.rs`（T01 里断言新字段）
- Modify: `apps/web/src/api.ts`（`Me.worldDay: number`）

**Interfaces:**
- Produces: `pub fn world_day(epoch_secs: i64, now_secs: i64) -> i64`，公式 `floor((now - epoch) / 86400) + 1`，`now < epoch` 时返回 1。
- Produces: `/me` 响应新增 `"worldDay": <i64>`（取 `worlds.epoch` 与数据库 `now()`）。

- [ ] **Step 1: 写失败测试**（town-core）：`world_day(0, 0) == 1`、`world_day(0, 86_399) == 1`、`world_day(0, 86_400) == 2`、`world_day(100, 50) == 1`。
- [ ] **Step 2:** `cargo test -p town-core` 预期 FAIL：`world_day` 未定义。
- [ ] **Step 3:** 实现 `world_day`；`/me` 查询 `extract(epoch from w.epoch)::BIGINT, extract(epoch from now())::BIGINT` 后调用它。
- [ ] **Step 4:** T01 里加断言 `me(&env, &alice).await["worldDay"] == 1`；带库跑 `cargo test --workspace -- --include-ignored` 通过。
- [ ] **Step 5: Commit** `feat: /me 返回世界日`

### Task 3: 暖木牌界面层

**Files:**
- Modify: `apps/web/src/style.css`（主题变量与像素边框：`.pixel-box`、`.btn`、`.btn.ghost`、`.btn.on`、`.btn.off`，见草图）
- Modify: `apps/web/src/components/IslandView.vue`（布局改为：全屏地图 + 左上岛名牌（含「世界第 N 天」）+ 右上金币 + 右侧抽屉（店铺卡 / 建造格子 + 计划 / 上架表单 / 岛史 / 世界目录）+ 左下提示 + 底部工具栏）
- Modify: `apps/web/src/components/JoinView.vue`、`apps/web/src/App.vue`（入驻页、访客提示页套同一主题）

**Interfaces:**
- Consumes: `Me.worldDay`（Task 2）、`IslandMap` 组件（Task 1，用法不变）。
- Produces: 抽屉开关状态 `drawerOpen: boolean`；窄屏（≤ 860px）默认收起，工具栏点「建造」「岛史」「世界目录」时展开。

- [ ] **Step 1:** 按草图 A 改样式与布局；建造三格显示图标（暂用 Task 1 的代码绘制小图，用 `<canvas>` 或 data URL）。
- [ ] **Step 2:** 工具栏：我的岛 / 世界地图 / 建造 / 背包（灰）/ 签名簿（灰）/ 岛史；访客视角把「建造」换成「回家」，并隐藏建造面板。
- [ ] **Step 3:** `npm run build` 通过；起服务在浏览器验证：主人视角完整走一遍放置→预览→确认；访客视角；窄屏 390×844 抽屉可收起；24 字店名不溢出。截图留证。
- [ ] **Step 4: Commit** `feat(web): 暖木牌界面布局`

### Task 4: PixelLab 素材生成与接入

> 前置：用户已重启 Claude 应用，会话里能看到 `pixellab` 工具。看不到就停下来请用户重启。

**Files:**
- Create: `apps/web/public/assets/sprites/{shop,home,tree}.png`、`apps/web/public/assets/icons/{coffee,tea,cake,bread,flower,gift}.png`
- Create: `apps/web/src/sprites.ts`、`apps/web/src/sprites.test.ts`
- Modify: `apps/web/src/IslandScene.ts`（preload 素材；有图用图，无图回退代码绘制）
- Modify: `apps/web/src/components/IslandView.vue`（商品图标改用 PNG）
- Modify: `assets/ASSETS.md`

**Interfaces:**
- Produces: `spriteKeyFor(kind: Kind, loaded: ReadonlySet<string>): string | null` —— 返回 `sprite-${kind}`；该键不在 `loaded` 中时返回 `null`（调用方回退到代码绘制）。
- Produces: `SPRITE_ANCHOR: Record<Kind, { x: number; y: number }>` —— 每种建筑底部中心对齐格子中心的原点（Phaser `setOrigin` 用）。

- [ ] **Step 1: 写失败测试** `sprites.test.ts`：`spriteKeyFor('shop', new Set(['sprite-shop'])) === 'sprite-shop'`、`spriteKeyFor('home', new Set()) === null`。
- [ ] **Step 2:** `npm test` 预期 FAIL。
- [ ] **Step 3:** 实现 `sprites.ts`；场景 `preload` 加载三张建筑图，`loaderror` 时不加入已加载集合。
- [ ] **Step 4: 生成（第 1 批，≤ 4 次）** 报数后生成风格母版：等距像素风咖啡店，暖色调、条纹遮阳篷、亮灯橱窗、透明背景，约 32×32；不满意最多重试 1 次。
- [ ] **Step 5: 生成（第 2 批，≤ 6 次）** 以店铺为风格参考生成住宅、树（各 ≤ 2 次），再试 1 张等距草地格（只为判断免费档地块效果，若接口不可用记录原因，地块保持代码绘制）。
- [ ] **Step 6: 生成（第 3 批，≤ 8 次）** 6 个商品图标（咖啡、茶、蛋糕、面包、花、礼物），32×32 透明背景，重试 ≤ 2 次。
- [ ] **Step 7:** 每张图登记 `assets/ASSETS.md`；累计次数写进提交说明。
- [ ] **Step 8:** `npm test`、`npm run build` 通过；浏览器里看建筑与地形风格是否统一，截图。
- [ ] **Step 9: Commit** `feat(web): 接入 PixelLab 生成的建筑与商品图标`

### Task 5: 字体与整体回归

**Files:**
- Create: `apps/web/public/fonts/`（像素字体文件）及其许可文本
- Modify: `apps/web/src/style.css`（`@font-face`）、`assets/ASSETS.md`（字体登记）、`README.md`（素材说明）

- [ ] **Step 1:** 向用户报字体文件名、来源、大小、许可（候选 Fusion Pixel 12px 简体），同意后下载；不同意则保持系统等宽字体，跳过本任务的字体部分。
- [ ] **Step 2:** 全量检查：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`、带库 `-- --include-ignored`、`cd apps/web && npm test && npm run build`。
- [ ] **Step 3:** 浏览器回归 Review Focus 五项，窗口缩放后点击仍对准格子；截图。
- [ ] **Step 4: Commit** `feat(web): 像素字体与回归`
