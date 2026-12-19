# M5b 共建地基 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 玩家用自己的 AI 按规范画图标或装饰建筑，本地校验、提 PR、自动检查、合并后随发版进游戏并署名，作者按 PR 发奖。

**Architecture:** 新 crate `town-assets`（不依赖 `town-core`、数据库、网络）负责规范、校验、预览和 `contrib/` 目录读取。`town-core` 在构建时经 `build.rs` 调 `town-assets` 读 `contrib/`，生成静态目录表，`Kind` 和 `Icon` 各加一个「贡献」变体。网页构建前用脚本把同一目录转成 JSON 并拷贝 PNG。发奖是 `town-server` 的一个子命令，复用 `admin_actions` 和账本。

**Tech Stack:** Rust 2024（`png`、`toml`、`base64`，已有 `sqlx`、`reqwest`、`rmcp`）；Vue 3 + Phaser + Vitest；GitHub Actions。

**Spec:** [docs/superpowers/specs/2026-12-19-m5b-co-creation-foundation-design.md](../specs/2026-12-19-m5b-co-creation-foundation-design.md)。执行者两份都要读。

## Global Constraints

- 金额一律整数游戏币；`town-core` 不读文件、不联网、不依赖数据库（`build.rs` 读文件不算运行时）。
- `contrib/` 里的数据文件不得携带任何数值规则：说明文件只允许 `title_zh`、`title_en`、`author`、`license`、`model`、`anchor_y`、`retired`。
- 贡献装饰：造价 5、每种每岛 5 件、每岛所有贡献装饰合计 20 件、占一格、无产出、不能开店。
- 画布：图标 32×32，装饰 32×48；PNG RGBA；不透明像素只用 `contrib/palette.hex` 的 16 色；alpha 只能是 0 或 255；四角透明；不透明像素图标 ≥ 40、装饰 ≥ 120；文件 ≤ 16 KiB；`anchor_y` 33–41，最低不透明行在 `anchor_y..=anchor_y+8`。
- `id` 匹配 `[a-z][a-z0-9-]{2,23}`；对外 JSON 里贡献素材写作 `c-<id>`。
- `license` 只能是 `CC0-1.0` 或 `CC-BY-4.0`；标题各 1–12 字。
- MCP `validate_asset` 输入上限 64 KiB（base64 解码后），不保存、不记录图片内容。
- 发奖金额 1..=100 000；同一仓库同一 PR 只发一次。
- 迁移只加表、放宽约束（线上先起新版再停旧版）。下一个迁移编号从 `0018` 起。
- 现有 61 张素材、`ci.yml` 不动。
- 提交前 `just check` 通过；涉及数据库的任务另跑 `just db && just test-db`。
- 新增依赖在提交说明里写明许可（`png`、`toml`、`base64` 均为 MIT/Apache-2.0）。

## Review Focus

1. **老版本读到不认识的 `c-<id>`**（素材来自更新的版本）：岛照常加载，显示为未知装饰；之后搬迁、拆除或再建别的东西，该行在库里的 `kind` 文本不变。→ Task 5 测试 `unknown_contrib_kind_survives_other_edits`。
2. **伪装或畸形的 PNG**（非 PNG、截断、动画 PNG、16 位或调色板模式、声称 60000×60000 的头）：返回一条可读的失败，不崩溃、不大量分配内存。→ Task 1 测试 `rejects_malformed_png_without_panic`。
3. **两次发奖并发执行同一个 PR**：恰好一次成功，余额只加一次。→ Task 8 测试 `concurrent_award_pays_once`。
4. **玩家在 PR 合并后改了 GitHub 用户名**：按数字编号仍能找到玩家并发奖；游戏里的 `@author` 保持合并时的写法。→ Task 8 测试 `award_matches_by_numeric_id_not_login`。
5. **下架（`retired`）的装饰已摆满 5 件的岛**：不能再建，但搬迁、拆除照常，回放照常，计入合计 20 件。→ Task 4 测试 `retired_decor_is_movable_but_not_buildable`。

---

### Task 1: `town-assets` 调色板与图片规则

**Files:**
- Create: `crates/town-assets/Cargo.toml`、`crates/town-assets/src/lib.rs`、`src/palette.rs`、`src/rules.rs`、`crates/town-assets/tests/rules.rs`
- Create: `contrib/palette.hex`
- Modify: `Cargo.toml`（workspace members 加 `crates/town-assets`）

**Interfaces:**
- Produces:
  - `pub enum AssetKind { Icon, Decor }`，`AssetKind::size(self) -> (u32, u32)`，`FromStr`/`as_str` 用 `"icon"`、`"decor"`
  - `pub const PALETTE: [[u8; 3]; 16]`（`include_str!("../../../contrib/palette.hex")` 在编译期解析，行数不是 16 则编译失败）
  - `pub struct Finding { pub rule: &'static str, pub ok: bool, pub message: String, pub details: Vec<String>, pub total: usize }`
  - `pub struct Report { pub kind: AssetKind, pub findings: Vec<Finding> }`，`Report::passed(&self) -> bool`，`Report::to_json(&self) -> serde_json::Value`
  - `pub struct Image { pub width: u32, pub height: u32, pub rgba: Vec<u8> }`
  - `pub fn decode(png: &[u8]) -> Result<Image, String>`
  - `pub fn validate(kind: AssetKind, png: &[u8], anchor_y: Option<u8>) -> Report`
  - 规则名（`Finding.rule`，稳定）：`file_size`、`decode`、`canvas`、`alpha`、`corners`、`palette`、`coverage`、`anchor`

- [ ] **Step 1: 产出调色板。** 用一次性脚本（放 scratchpad，不入库）对 `apps/web/public/assets/{icons,people,sprites}/*.png` 的全部不透明像素做中位切分量化到 16 色，再手调：必须含一档深棕轮廓色、暖木色、奶油色、红、橙、黄、两档绿、两档蓝、至少两档灰阶。写入 `contrib/palette.hex`，16 行 `#rrggbb`，按明度从暗到亮排。把 16 色各画成色块的预览图发给作者过目后再继续。
- [ ] **Step 2: 写失败测试** `crates/town-assets/tests/rules.rs`。测试图用辅助函数在内存里生成（`fn canvas(kind, f: impl Fn(u32,u32)->[u8;4]) -> Vec<u8>`，用 `png` 编码），不提交二进制样例：
  - `valid_icon_passes` / `valid_decor_passes`：全用 `PALETTE[0]` 画一个居中实心块（装饰块底边落在 y=40，`anchor_y=38`），`passed()` 为真，8 条 finding 全 `ok`（图标没有 `anchor`，7 条）。
  - `wrong_canvas_fails`：31×32 → `canvas` 失败，`message` 含 `32 × 32`。
  - `off_palette_pixel_reports_position_and_nearest`：(12,30) 设为 `PALETTE[3]` 的 R 加 2 → `palette` 失败，`details[0]` 含 `(12, 30)`、该色的 `#rrggbb` 与最接近色的 `#rrggbb`。
  - `palette_details_capped_at_ten`：40 个违规像素 → `details.len() == 10`、`total == 40`。
  - `semi_transparent_fails`（alpha 128 → `alpha`）、`opaque_corner_fails`（`corners`）、`too_sparse_fails`（图标 39 个像素 → `coverage`）。
  - `anchor_out_of_range_fails`（`anchor_y=42`）、`floating_decor_fails`（最低不透明行 y=30、`anchor_y=38` → `anchor`）、`decor_without_anchor_fails`（`None` → `anchor`，说明需要 `anchor_y`）。
  - `oversize_file_fails`：16 KiB + 1 字节 → `file_size` 失败且不尝试解码。
  - `rejects_malformed_png_without_panic`：依次喂 `b"GIF89a..."`、截断到一半的合法 PNG、16 位色深 PNG、调色板模式 PNG、IHDR 声称 60000×60000 的 PNG、APNG → 每个都返回 `decode` 失败且带中文说明，不 panic。
- [ ] **Step 3: 运行** `cargo test -p town-assets --test rules`，预期：编译失败（crate 不存在）。
- [ ] **Step 4: 实现。** `decode` 先读 IHDR，宽高任一超过 64 即拒绝，再解码；只接受 8 位 RGBA、非动画。`validate` 中 `decode` 或 `canvas` 失败时，后续规则不再运行（不产出 finding）。最接近色按 RGB 欧氏距离。`message` 全用中文。
- [ ] **Step 5: 运行** `cargo test -p town-assets`，预期全过；`just clippy` 无警告。
- [ ] **Step 6: Commit** `feat(assets): 调色板与素材图片校验规则`

### Task 2: 说明文件、`contrib/` 目录检查与命令行

**Files:**
- Create: `crates/town-assets/src/meta.rs`、`src/catalog.rs`、`src/git.rs`、`src/main.rs`、`crates/town-assets/tests/catalog.rs`
- Create: `contrib/icons/.gitkeep`、`contrib/decor/.gitkeep`

**Interfaces:**
- Consumes: Task 1 的 `AssetKind`、`validate`、`Report`、`Finding`
- Produces:
  - `pub struct Meta { pub title_zh: String, pub title_en: String, pub author: String, pub license: License, pub model: String, pub anchor_y: Option<u8>, pub retired: bool }`（`#[serde(deny_unknown_fields)]`，`retired` 缺省 false）
  - `pub enum License { Cc0, CcBy4 }`，serde 写作 `CC0-1.0`、`CC-BY-4.0`
  - `pub fn parse_meta(kind: AssetKind, toml: &str) -> Result<Meta, Vec<Finding>>`（规则名 `meta`）
  - `pub struct Entry { pub kind: AssetKind, pub id: String, pub meta: Meta, pub png: Vec<u8> }`
  - `pub fn load(contrib_dir: &Path) -> Result<Vec<Entry>, Vec<Finding>>`：按 `(kind, id)` 排序，供 Task 4 的 `build.rs` 和本任务命令行共用
  - `pub struct CheckOptions<'a> { pub base: Option<&'a str>, pub pr_author: Option<&'a str> }`
  - `pub fn check_all(repo_root: &Path, opts: &CheckOptions) -> Vec<(String, Report)>`：键为 `icons/<id>` 或 `decor/<id>`，另有一项 `contrib` 放目录级 finding（规则名 `pairing`、`id`、`unique`、`frozen`、`pr_author`）
  - 命令行 `town-assets check <icon|decor> <png> [--meta <toml>] [--preview <out.png>] [--json]`、`town-assets check-all [--base <ref>] [--pr-author <login>] [--json] [--previews <dir>]`；有失败退出码 1，用法错误退出码 2。`--preview`/`--previews` 在 Task 3 接上，本任务先解析参数并忽略。

- [ ] **Step 1: 写失败测试** `tests/catalog.rs`，每个测试在 `tempfile::tempdir()` 里搭 `contrib/`，需要基线的测试在里面 `git init`、提交、打标签 `v0.0.1`：
  - `parse_meta_rejects_unknown_field`（多一个 `cost = 1` → `meta` 失败，说明含 `cost`）、`rejects_license_not_listed`（`MIT`）、`rejects_title_over_12_chars`、`icon_meta_must_not_have_anchor`、`decor_meta_requires_anchor`、`rejects_empty_author_or_model`。
  - `author` 须匹配 GitHub 用户名字符集 `[A-Za-z0-9-]{1,39}`：`rejects_author_with_at_sign`。
  - `load_sorts_and_pairs`：两个图标一个装饰 → 顺序为 decor 在 icon 之后（按 `AssetKind` 声明顺序 Icon、Decor）且 id 升序。
  - `png_without_toml_fails` / `toml_without_png_fails`（`pairing`）、`bad_id_fails`（`Ab`、`a`、25 个字符 → `id`）。
  - `same_id_in_icons_and_decor_is_allowed`（各自唯一即可）。
  - `frozen_asset_cannot_change_png` / `..._author` / `..._anchor` / `..._be_deleted` / `..._be_renamed`：相对 `--base v0.0.1` 改动 → `frozen` 失败并指名文件。
  - `frozen_asset_may_change_titles_and_retire`：只改 `title_zh` 并加 `retired = true` → 通过。
  - `unreleased_asset_is_free_to_change`：基线里没有的素材任意改 → 通过。
  - `base_without_contrib_dir_passes`：基线标签里没有 `contrib/` → `frozen` 规则通过。
  - `new_asset_author_must_match_pr_author`：`author = "alice"`、`--pr-author Bob` → `pr_author` 失败；`--pr-author ALICE` → 通过；基线里已有的别人素材不受影响。
- [ ] **Step 2: 运行** `cargo test -p town-assets --test catalog`，预期编译失败。
- [ ] **Step 3: 实现。** `git.rs` 只有两个函数：`ls_tree(repo, base, "contrib") -> Vec<String>` 和 `show(repo, base, path) -> Option<Vec<u8>>`，都用 `std::process::Command::new("git")`；`base` 不存在时返回带说明的 `frozen` 失败。`frozen` 比较 PNG 字节全等，以及说明文件里除 `title_zh`、`title_en`、`retired` 之外的字段全等；`retired` 只能从 false 变 true。
- [ ] **Step 4: 运行** `cargo test -p town-assets`，预期全过。再手动 `cargo run -p town-assets -- check-all`，预期输出「contrib：0 件素材，全部通过」，退出码 0。
- [ ] **Step 5: Commit** `feat(assets): 说明文件、目录检查与 town-assets 命令行`

### Task 3: 预览图

**Files:**
- Create: `crates/town-assets/src/preview.rs`、`crates/town-assets/tests/preview.rs`
- Modify: `crates/town-assets/src/main.rs`（接上 `--preview`、`--previews`）

**Interfaces:**
- Consumes: `Image`、`decode`、`AssetKind`
- Produces: `pub fn render(kind: AssetKind, png: &[u8], anchor_y: Option<u8>) -> Option<Vec<u8>>`：返回 PNG 字节；素材解码失败返回 `None`。输出固定 384×288。

预览底图由代码绘制，不提交截图（规格 §11 留给实现方）：用 `apps/web/src/terrainArt.ts` 里草地和沙滩的主色画 3×3 个 32×16 的等距地块，整体 4 倍最近邻放大。装饰贴在中间地块，锚点 `(16, anchor_y)` 对齐地块中心；左右各贴 `apps/web/public/assets/sprites/home.png` 和 `tree.png`（`include_bytes!`，锚点取 `sprites.ts` 的 33 和 38）。图标预览是一块暖木色面板上三格卡片：左右是 `icons/coffee.png`、`icons/bread.png`，中间是待验图标，每格下方另画一个 1 倍原尺寸。

- [ ] **Step 1: 写失败测试**：`decor_preview_is_384x288_png`；`preview_places_anchor_on_center_tile`（装饰只在 `(16, 38)` 有一个 `PALETTE[0]` 像素、`anchor_y=38` → 输出里中心地块中心对应的 4×4 像素块是该色）；`same_input_same_bytes`（两次调用字节全等）；`undecodable_returns_none`；`off_palette_asset_still_previews`（校验不过也出图）。
- [ ] **Step 2: 运行**，预期失败。
- [ ] **Step 3: 实现**并接上命令行两个参数（`--previews <dir>` 为每件素材写 `<dir>/<icons|decor>-<id>.png`）。
- [ ] **Step 4: 运行** `cargo test -p town-assets`，预期全过。手动对 `apps/web/public/assets/sprites/bench.png` 跑 `check decor ... --preview` 并打开预览图，确认摆位合理（该图校验会因调色板失败，这是预期）。
- [ ] **Step 5: Commit** `feat(assets): 校验预览图`

### Task 4: `town-core` 接入贡献目录

**Files:**
- Create: `crates/town-core/build.rs`、`crates/town-core/src/contrib.rs`
- Modify: `crates/town-core/Cargo.toml`（`[build-dependencies] town-assets = { path = "../town-assets" }`）、`src/lib.rs`（`Kind`、`RuleError`）、`src/island.rs`（`Icon`、建造校验）、`src/economy.rs`、`src/design.rs`、`src/replay.rs`（补全 match）
- Test: `crates/town-core/src/contrib.rs` 内 `#[cfg(test)]`，`crates/town-core/src/island.rs` 现有测试模块

**Interfaces:**
- Consumes: `town_assets::catalog::load`
- Produces:
  - `pub struct ContribAsset { pub id: &'static str, pub title_zh: &'static str, pub title_en: &'static str, pub author: &'static str, pub anchor_y: u8, pub retired: bool }`（图标的 `anchor_y` 为 0）
  - `pub static DECOR: &[ContribAsset]`、`pub static ICONS: &[ContribAsset]`（`build.rs` 生成到 `OUT_DIR/contrib_table.rs`，`include!` 进来；`cargo:rerun-if-changed=../../contrib`）
  - `#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct DecorRef(u16)`、`pub struct IconRef(u16)`，各有 `fn asset(self) -> &'static ContribAsset`、`fn by_id(id: &str) -> Option<Self>`、`fn all() -> impl Iterator<Item = Self>`；Serialize 写 `"c-<id>"`，Deserialize 只接受目录里有的 id
  - `Kind::Contrib(DecorRef)`、`Kind::UnknownDecor`、`Icon::Contrib(IconRef)`
  - `pub const CONTRIB_DECOR_COST: u32 = 5`、`CONTRIB_DECOR_LIMIT: usize = 5`、`CONTRIB_DECOR_TOTAL_LIMIT: usize = 20`
  - `RuleError::ContribLimitReached`，`code()` 为 `"CONTRIB_LIMIT_REACHED"`；`RuleError::Retired`，`code()` 为 `"RETIRED"`
  - `Kind::is_contrib(self) -> bool`（`Contrib` 与 `UnknownDecor` 都为真）

`Kind::UnknownDecor` 只由服务端加载时构造（Task 5），不实现 Deserialize 入口、不可建造；`cost()` 5、`limit()` 5，占格、无产出，计入合计 20 件。TS 侧：`Kind`、`Icon` 的导出类型在原有字面量之外并上 `` `c-${string}` ``，`Kind` 另并上 `"c-unknown"`；用 `#[ts(type = ...)]` 或手写 `TS` 实现均可，以 `apps/web/src/generated/Kind.ts`、`Icon.ts` 的实际输出为准并提交。

测试需要目录里有素材，但真实 `contrib/` 起初为空，所以测试用一套固定样例：

- 新建 `crates/town-core/tests/fixtures/contrib/`，放三件按 Task 1 测试辅助同样方式生成并提交的合格素材：`icons/test-star`、`decor/test-crate`、`decor/test-old`（`retired = true`），`author` 都写 `fixture-bot`。
- `town-core` 加 feature `contrib-fixtures`。`build.rs` 检查环境变量 `CARGO_FEATURE_CONTRIB_FIXTURES`：有则读 fixtures 目录，没有则读 `../../contrib`。正式构建不开这个 feature。
- `town-core` 的 `[dev-dependencies]` 加 `town-core = { path = ".", features = ["contrib-fixtures"] }` 自引用，使它自己的测试带样例；`town-server` 的 `[dev-dependencies]` 同样开启（Task 5 用）。

- [ ] **Step 1: 写失败测试：**
  - `contrib_kind_round_trips_as_prefixed_string`：`serde_json::to_string(&Kind::Contrib(DecorRef::by_id("test-crate").unwrap()))` 等于 `"\"c-test-crate\""`，反序列化回原值；`"c-nope"` 反序列化失败；`"bench"` 仍得到 `Kind::Bench`。
  - `contrib_icon_round_trips`：`"c-test-star"`。
  - `contrib_ids_do_not_collide_with_builtins`：`DECOR` 的 id 不等于任何 `Kind::ALL` 的名字，`ICONS` 同理（规格 §4 的冲突规则在这里守，Task 9 的工作流会跑这条测试）。
  - `contrib_decor_costs_5_and_limits_5`：建第 6 件 `test-crate` → `RuleError::LimitReached`。
  - `contrib_total_limit_is_20`：用状态直接塞入 20 件贡献装饰（混合 `test-crate`、`UnknownDecor`、`test-old`）后再建一件 → `ContribLimitReached`，余额不变。
  - `retired_decor_is_movable_but_not_buildable`：建 `test-old` → `Retired`；状态里已有的 `test-old` 可搬迁、可拆除；回放含它的事件序列结果一致。
  - `retired_icon_cannot_be_listed_but_existing_listing_stays`。
  - `contrib_decor_produces_nothing`：经济结算里不产出任何资源。
- [ ] **Step 2: 运行** `cargo test -p town-core`，预期编译失败。
- [ ] **Step 3: 实现。** 生成表按 id 升序，`DecorRef` 存下标。所有对 `Kind` 的 `match` 显式补上两个新变体，不用 `_` 通配。`Kind::ALL` 保持只含内置种类。
- [ ] **Step 4: 运行** `cargo test -p town-core`，预期全过；再 `cargo build -p town-core`（不带样例、真实目录为空也要能编译）；`git diff apps/web/src/generated` 只有 `Kind.ts`、`Icon.ts` 变化。
- [ ] **Step 5: Commit** `feat(core): 贡献图标与贡献装饰进入规则层`

### Task 5: `town-server` 存取与对外目录

**Files:**
- Create: `crates/town-server/migrations/0018_contrib_kinds.sql`、`crates/town-server/tests/m5b_contrib.rs`
- Modify: `crates/town-server/src/commands.rs`（`parse_kind`、`kind_str` 及图标的对应函数、写库路径）、`src/api.rs`（`island_json`、新路由）

**Interfaces:**
- Consumes: Task 4 的 `Kind::Contrib`、`Kind::UnknownDecor`、`DecorRef`、`IconRef`、`DECOR`、`ICONS`
- Produces:
  - `GET /api/v1/contrib` → `{"decor":[{"id":"c-<id>","titleZh","titleEn","author","anchorY","retired","cost":5}],"icons":[{"id","titleZh","titleEn","author","retired"}]}`，无需登录，`Cache-Control: no-store`
  - `island_json` 的 `prices` 增加每个贡献装饰的 `"c-<id>": 5`
  - 迁移：`buildings_kind_check` 改为原枚举列表 `OR kind ~ '^c-[a-z][a-z0-9-]{2,23}$'`；商品图标列若有枚举约束同样放宽（先查 `migrations/` 里 listings 相关约束，没有则不动）

- [ ] **Step 1: 写失败测试** `tests/m5b_contrib.rs`（`#[ignore]` 的数据库测试，沿用 `tests/common`）：
  - `build_contrib_decor_charges_5_and_persists`：建 `c-test-crate` → 余额减 5；重新加载岛，建筑还在，`kind` 为 `c-test-crate`。
  - `sixth_of_a_kind_and_21st_total_are_rejected`：错误码分别为 `LIMIT_REACHED`、`CONTRIB_LIMIT_REACHED`，余额不变。
  - `list_with_contrib_icon_and_buy`：用 `c-test-star` 上架，访客购买后背包里的物品图标是 `c-test-star`。
  - `unknown_contrib_kind_survives_other_edits`：直接往 `buildings` 插入一行 `kind = 'c-from-future'`；`GET` 岛返回 200，该建筑 `kind` 为 `"c-unknown"`；随后岛主再建一棵树、搬迁另一座建筑、拆除一座建筑，每步之后查库，该行 `kind` 仍是 `c-from-future`；拆除该行本身成功。
  - `contrib_endpoint_lists_fixtures`：返回里有 `c-test-crate`（`cost` 5、`author` `fixture-bot`）和 `retired: true` 的 `c-test-old`。
  - `prices_include_contrib_decor`。
- [ ] **Step 2: 运行** `just db && cargo test -p town-server --test m5b_contrib -- --include-ignored`，预期失败。
- [ ] **Step 3: 实现。** `parse_kind`：以 `c-` 开头且目录里没有的 → `Kind::UnknownDecor`；其他不认识的仍报「建筑数据损坏」。先读一遍 `commands.rs` 和 `commands/design.rs` 的写库路径，确认建筑行是按行增删改还是整岛重写：若有任何路径会把内存里的 `Kind` 写回已有行的 `kind` 列，改成不更新该列（搬迁只改坐标）。`kind_str(Kind::UnknownDecor)` 返回 `"c-unknown"`，只用于对外 JSON，不得用于 INSERT（加 `debug_assert!` 并在测试里覆盖）。
- [ ] **Step 4: 运行** `just test-db`，预期全过（含 T01–T12 既有回归）。
- [ ] **Step 5: Commit** `feat(server): 贡献素材的存取、宽容读取与目录接口`

### Task 6: 网页接入与署名

**Files:**
- Create: `apps/web/scripts/contrib.mjs`、`apps/web/src/contrib.ts`、`apps/web/src/contrib.test.ts`
- Modify: `apps/web/package.json`（`predev`、`prebuild`、`pretest` 跑脚本；devDependency `smol-toml`）、`apps/web/.gitignore`（`src/contrib.generated.json`、`public/assets/contrib/`）、`src/sprites.ts`、`src/IslandScene.ts`、`src/labels.ts`、`src/errors.ts`、`src/locales/*`、`src/components/IslandView.vue`、`BuyDialog.vue`、`InventoryPanel.vue`、`ProposalCard.vue`
- Modify: `Dockerfile`（确认网页构建阶段能读到仓库根的 `contrib/`，必要时加 `COPY contrib contrib`）

**Interfaces:**
- Consumes: 仓库根 `contrib/`；Task 5 的 `c-<id>` 写法与错误码
- Produces（`src/contrib.ts`）:
  - `interface ContribAsset { id: string; titleZh: string; titleEn: string; author: string; anchorY?: number; retired: boolean }`
  - `CONTRIB_DECOR: ContribAsset[]`、`CONTRIB_ICONS: ContribAsset[]`（来自 `contrib.generated.json`）
  - `isContrib(name: string): boolean`（`c-` 前缀）
  - `contribOf(name: string): ContribAsset | undefined`
  - `bylineOf(name: string): string | null`：内置返回 `null`；贡献素材返回 `@author`；`c-unknown` 及目录里没有的返回 `null`
  - `spriteUrl(kind)`、`ICON_URL(icon)` 对 `c-<id>` 返回 `/assets/contrib/decor/<id>.png`、`/assets/contrib/icons/<id>.png`；锚点取 `{ x: 16, y: anchorY }`

脚本读 `../../contrib/{icons,decor}/*.toml`（环境变量 `TOWN_CONTRIB_DIR` 可改，测试指向 `crates/town-core/tests/fixtures/contrib`），写 JSON 并拷贝 PNG；目录为空时写出两个空数组。脚本不做校验（校验在 `town-assets`）。

署名四处（规格 §5），文案走 i18n：中文「由 @{author} 绘制」，英文「Art by @{author}」。

- [ ] **Step 1: 写失败测试** `contrib.test.ts`（`pretest` 以 fixtures 目录生成）：`bylineOf('c-test-crate') === '@fixture-bot'`；`bylineOf('bench') === null`；`bylineOf('c-unknown') === null`；`spriteUrl('c-test-crate')` 与 `ICON_URL('c-test-star')` 的路径；锚点取自 `anchorY`；`labels` 对 `c-test-crate` 按语言返回 `titleZh`/`titleEn`，对 `c-unknown` 返回「未知装饰」/「Unknown decoration」；`errors` 对 `CONTRIB_LIMIT_REACHED`、`RETIRED` 有中英文说明（「岛上贡献装饰已达 20 件」「这件素材已下架，不能再新建」）。`sprites.test.ts` 补一条：`SPRITE_KINDS` 包含未下架的贡献装饰。
- [ ] **Step 2: 运行** `cd apps/web && npm test`，预期失败。
- [ ] **Step 3: 实现**脚本与 `contrib.ts`，改 `sprites.ts`、`labels.ts`、`errors.ts`、`IslandScene.ts`（预加载贡献贴图；`c-unknown` 和加载失败的走现有 `buildingArt` 代码绘制兜底）。
- [ ] **Step 4: 改四处界面：** `IslandView.vue` 的建造菜单在内置装饰之后列出未下架的贡献装饰、开店图标选择列出未下架的贡献图标，名称旁显示署名；`BuyDialog.vue` 商品卡、`InventoryPanel.vue` 背包物品在图标旁显示署名；点击岛上建筑的信息牌显示「由 @author 绘制」。`ProposalCard.vue` 能正常显示含贡献种类的 AI 提案。
- [ ] **Step 5: 运行** `just web-check`，预期全过。
- [ ] **Step 6: 浏览器验证。** 临时把 fixtures 三件拷进 `contrib/`（验证完删除，不提交），`just db && just dev`，用两个测试身份：A 建 `test-crate`、用 `test-star` 开店；B 访问并购买。四处署名各截图一张；375 px 宽再看一遍长标题不溢出。
- [ ] **Step 7: Commit** `feat(web): 贡献素材进入建造菜单与图标选择，四处署名`

### Task 7: MCP 工具

**Files:**
- Modify: `crates/town-tools/Cargo.toml`（依赖 `town-assets`、`base64`）、`crates/town-tools/src/tools.rs`
- Create: `contrib/README.md`、`contrib/PROMPT.md`
- Test: `crates/town-tools/src/tools.rs` 现有测试模块；`crates/town-server/tests/remote_mcp.rs` 加一条

**Interfaces:**
- Consumes: `town_assets::{validate, preview::render, AssetKind, PALETTE}`
- Produces:
  - 工具 `get_asset_guide`（无参数）→ 一段文本：`include_str!` 的 `contrib/README.md` 与 `contrib/PROMPT.md`，其中 `{{PALETTE}}` 占位替换为 16 个色值
  - 工具 `validate_asset { kind: "icon"|"decor", pngBase64: string, anchorY?: number }` → 第一块内容是 `Report::to_json()` 外加 `"passed"`；有预览时第二块是 `image/png` 图片内容
  - `docs/connect-ai.md` 工具表加这两行，「试试这些话」加一句「按 Token Town 的素材规范画一个提灯图标，校验通过后告诉我怎么提交。」

`contrib/README.md` 写规格 §4 的规范表、说明文件字段、命名规则、提交步骤（fork、放两个文件、本地 `cargo run -p town-assets -- check ...`、提 PR、合并后等发版、绑定 GitHub 才能收到奖励）、授权要求；中英文各一节。`contrib/PROMPT.md` 是交给 AI 的通用提示词：画风（等距、深棕轮廓、暖色块状阴影、无抗锯齿、无渐变）、画布与透明要求、`{{PALETTE}}`、「出图后调用 `validate_asset`，按报告逐条修到通过，再把预览图给用户看」。两份文档里的数值必须与 Global Constraints 一致。

- [ ] **Step 1: 写失败测试：** `validate_asset_returns_report_and_image`（合格图标 → `passed: true`，结果有两块内容，第二块 mime 为 `image/png`）；`validate_asset_rejects_over_64_kib`（解码后 64 KiB + 1 → 工具错误，说明含 `64 KiB`）；`validate_asset_rejects_bad_base64`；`validate_asset_works_without_island_or_proposal_scope`（只读凭据也能调）；`get_asset_guide_contains_all_16_colours_and_no_placeholder`；`guide_numbers_match_constants`（文本含 `32 × 32`、`32 × 48`、`16 KiB`）。`remote_mcp.rs`：经远程 MCP 调 `validate_asset` 得到同样的报告。
- [ ] **Step 2: 运行** `cargo test -p town-tools`，预期失败。
- [ ] **Step 3: 实现。** 工具说明用中文，写明「不保存图片、不改变游戏状态」。不把图片内容写进日志。
- [ ] **Step 4: 运行** `just test` 与 `just test-db`，预期全过。
- [ ] **Step 5: Commit** `feat(mcp): get_asset_guide 与 validate_asset，素材规范与通用提示词`

### Task 8: 发奖

**Files:**
- Create: `crates/town-server/migrations/0019_pr_awards.sql`、`crates/town-server/src/award.rs`、`crates/town-server/tests/m5b_award.rs`
- Modify: `crates/town-server/src/lib.rs`（`pub mod award`）、`src/main.rs`（子命令）、`apps/admin/src/api.ts` 与显示处置类型的视图（`award` 的中文标签「贡献奖励」）、`apps/web/src/economy.ts` 或账本原因的标签处（`pr_award` → 「贡献奖励 · PR #n」/「Contribution reward · PR #n」）

**Interfaces:**
- Produces:
  - `pub struct PullRequest { pub repo: String, pub number: u64, pub title: String, pub merged: bool, pub author_id: i64, pub author_login: String }`
  - `pub async fn fetch_pr(repo: &str, number: u64, token: Option<&str>, api_base: &str) -> Result<PullRequest, AwardError>`（`GET {api_base}/repos/{repo}/pulls/{number}`，带 `User-Agent: token-town`；404 → `PrNotFound`）
  - `pub struct AwardOutcome { pub player_id: i64, pub nickname: String, pub amount: i64, pub balance: i64, pub action_id: i64 }`
  - `pub enum AwardError { PrNotFound, NotMerged, AuthorNotBound { login: String }, NotMember, AlreadyAwarded { action_id: i64 }, InvalidAmount, AdminNotFound, Github(String), Db(sqlx::Error) }`，`Display` 为中文说明
  - `pub async fn award(pool: &PgPool, world_id: i64, pr: &PullRequest, amount: i64, admin: &str, reason: Option<&str>) -> Result<AwardOutcome, AwardError>`
  - 命令 `town-server award <PR 编号> <金额> --admin <用户名> [--reason <说明>]`；环境变量 `TOWN_CONTRIB_REPO`（默认 `xiangdong1987/token-town`）、`TOWN_GITHUB_TOKEN`（可选）、`TOWN_GITHUB_API_URL`（默认 `https://api.github.com`）
- 迁移 `0019`：
  - `admin_actions.action` 的 CHECK 加 `'award'`
  - `ledger_admin_adjust` 改为 `(reason IN ('admin_adjust','pr_award')) = (admin_action_id IS NOT NULL)`；若 `ledger.reason` 另有枚举约束，加 `'pr_award'`
  - `CREATE TABLE pr_awards (repo TEXT NOT NULL, pr_number BIGINT NOT NULL, admin_action_id BIGINT NOT NULL REFERENCES admin_actions(id), player_id BIGINT NOT NULL REFERENCES players(id), amount INTEGER NOT NULL CHECK (amount BETWEEN 1 AND 100000), created_at TIMESTAMPTZ NOT NULL DEFAULT now(), PRIMARY KEY (repo, pr_number))`，挂 `forbid_change` 触发器

处置记录：`action='award'`，`reason` 缺省为 `合并贡献 PR #<n>`，`payload` 为 `{"repo","pr","title","authorLogin","authorId","amount"}`，`idempotency_key` 为 `award:<repo>#<n>`。`repo` 存小写。

- [ ] **Step 1: 写失败测试** `tests/m5b_award.rs`（`#[ignore]`，直接构造 `PullRequest` 调 `award`，不联网）：
  - `award_credits_bound_author`：余额加 50；`ledger` 多一行 `reason='pr_award'` 且 `admin_action_id` 非空；`admin_actions` 多一行 `action='award'`，`payload.pr` 为 PR 编号；`pr_awards` 一行。
  - `second_award_is_rejected`：`AlreadyAwarded`，余额、三张表行数不变。
  - `concurrent_award_pays_once`：两个 `tokio::spawn` 同时发同一 PR → 恰一个 `Ok`，余额只加一次。
  - `same_pr_number_in_other_repo_is_separate`；`repo_match_is_case_insensitive`（`Owner/Repo` 与 `owner/repo` 视为同一个）。
  - `unmerged_pr_is_rejected`、`unbound_author_is_rejected`（说明含该 GitHub 用户名和「尚未绑定」）、`non_member_is_rejected`。
  - `award_matches_by_numeric_id_not_login`：`external_identities.login` 是旧名、`PullRequest.author_login` 是新名、编号相同 → 成功。
  - `amount_bounds`：0、-1、100 001 → `InvalidAmount`；1 与 100 000 成功。
  - `viewer_or_disabled_or_unknown_admin_is_rejected`：三种都是 `AdminNotFound`，库无变化。
  - `frozen_member_still_receives_award`。
  - `fetch_pr_maps_404_and_merged_flag`：起一个本地 `axum` 假 GitHub，覆盖 404、`merged: false`、`merged: true`、非 JSON 响应（→ `Github`）。
  - 既有 `tests/admin.rs` 的调整单用例仍通过（约束放宽没破坏它）。
- [ ] **Step 2: 运行**，预期编译失败。
- [ ] **Step 3: 实现。** 事务内顺序：查 admin → 按 `(provider='github', subject=author_id)` 找玩家 → `SELECT ... FOR UPDATE` 锁成员行（与调整单同一把锁）→ 查 `pr_awards` → 写 `admin_actions` → 写 `ledger` → 更新余额 → 写 `pr_awards`。`pr_awards` 主键冲突映射为 `AlreadyAwarded`。`main.rs` 的子命令打印 `已给 <昵称> 发放 <金额> 币，余额 <余额>（处置记录 #<id>）`；出错打印 `AwardError` 的说明并以非 0 退出。
- [ ] **Step 4: 运行** `just test-db`、`just admin-check`、`just web-check`，预期全过。
- [ ] **Step 5: Commit** `feat(server): town-server award 按 PR 发放贡献奖励`

### Task 9: PR 自动检查、仓库守护与文档

**Files:**
- Create: `.github/workflows/contrib.yml`、`.github/CODEOWNERS`、`.github/pull_request_template.md`
- Modify: `CONTRIBUTING.md`、`assets/ASSETS.md`、`README.md`、`docs/technical-design.md`、`docs/game-design.md`、`docs/connect-ai.md`（Task 7 已加工具行，这里只核对）、`justfile`

**Interfaces:**
- Consumes: `town-assets check-all`（Task 2）、`contrib_ids_do_not_collide_with_builtins`（Task 4）

- [ ] **Step 1: `contrib.yml`。** `on: pull_request` 且 `paths: ['contrib/**', 'crates/town-assets/**']`；`permissions: contents: read`；不使用任何 secret。步骤：`actions/checkout`（`fetch-depth: 0`，取标签）→ 装工具链 → `BASE=$(git tag --list 'v[0-9]*' --sort=-v:refname | head -n1)` → `cargo run -p town-assets --locked -- check-all ${BASE:+--base "$BASE"} --pr-author "$PR_AUTHOR" --previews previews | tee -a "$GITHUB_STEP_SUMMARY"`，其中 `PR_AUTHOR` 经 `env:` 从 `github.event.pull_request.user.login` 传入（不直接插进脚本文本）→ `cargo test -p town-core --locked contrib_ids_do_not_collide_with_builtins` → `actions/upload-artifact` 上传 `previews/`（`if: always()`）。
- [ ] **Step 2: `CODEOWNERS`**：`/crates/town-core/`、`/crates/town-server/`、`/crates/town-assets/`、`/.github/`、`/contrib/palette.hex`、`/contrib/README.md`、`/contrib/PROMPT.md` 归 `@xiangdong1987`。
- [ ] **Step 3: PR 模板**：改动类型勾选；素材三项勾选（授权为 CC0 或 CC BY 4.0；所用 AI 模型已写在说明文件里且符合其使用条款；本地 `town-assets check` 已通过）；一行提醒「奖励只发给已在游戏里绑定 GitHub 的账号」。
- [ ] **Step 4: `justfile`** 加 `assets-check: cargo run -p town-assets --locked -- check-all`，并入 `check`。
- [ ] **Step 5: 文档。** `CONTRIBUTING.md` 加「贡献素材」节指向 `contrib/README.md`；`assets/ASSETS.md` 加一节说明贡献素材以 `contrib/` 下说明文件为准，并登记预览用到的 `home.png`、`tree.png`、`coffee.png`、`bread.png` 被编进 `town-assets`；`README.md` 当前阶段改为 M5b、路线表该行更新；`docs/technical-design.md` 记录 `town-assets`、`pr_awards`、`award` 处置类型、`GET /api/v1/contrib`、未知贡献种类的宽容读取，并在「服务器对外请求仅限身份提供方」处补上发奖命令读取公开 PR 信息；`docs/game-design.md` §4 建筑表后加贡献装饰的价格与两条上限。新建 `docs/co-creation-ops.md`：发奖命令用法与各种报错的含义、发错后用调整单扣回、开启 `main` 分支保护「需要代码所有者审核」的逐步操作及管理员绕过的取舍、发版后素材冻结规则。
- [ ] **Step 6: 验证。** 本地用 `act` 不强求；改为手动跑工作流里的三条命令，各自在一个放了合格 fixture 的临时分支和一个放了多一色图标的临时分支上，预期前者退出 0、后者退出 1 且摘要指出像素位置。`just check` 全过。
- [ ] **Step 7: Commit** `ci: 贡献素材自动检查、CODEOWNERS 与 PR 模板；文档更新`

### Task 10: 整体验收

- [ ] **Step 1:** 逐行过规格 §10 验收表，每行记下实际命令和结果。「三处报告逐条一致」用同一张故意多一色的图分别跑 `town-assets check --json`、MCP `validate_asset`、`check-all --json`，比对 finding 列表。
- [ ] **Step 2:** `just check && just db && just test-db` 全过；`git status` 干净（无残留 fixture 在 `contrib/`）。
- [ ] **Step 3:** 向作者报告：实际命令与结果、四处署名截图、预览图样例、16 色色板、已知限制（真实 GitHub 往返与真实 AI 出图未验、分支保护需作者手动开启）。
