# 岛上奇观 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 玩家的 AI 提交一件由很多图块组成的「奇观」，玩家在网页确认后它立在自己岛上、占格子、访客可见，并带举报与运营下架。

**Architecture:** 奇观是规则里的独立对象：`IslandState` 多一个奇观列表（编号 + 格子），建成和拆除各是一条岛史事件，回放照常折叠。图片（一张图集 PNG）存在规则之外的 `wonders` 表，按编号从单独的接口取。校验放在 `town-assets`，MCP 自查、提交、确认三处共用。网页用单独一层在运行时加载图集。

**Tech Stack:** Rust（town-assets、town-core、town-server：axum + sqlx + PostgreSQL、town-tools：rmcp），Vue 3 + Phaser（apps/web），Vue 3（apps/admin），ts-rs 生成类型。

**Spec:** `docs/superpowers/specs/2026-12-23-island-wonders-design.md`（执行者两份都要读；计划和规格冲突时以规格为准）。

## Global Constraints

- 每块宽 32 像素；`pieceHeight` 只能是 48、64、80、96；一件奇观 1–24 种块、1–128 格，一格一块。
- 落点固定：每块的 (16, `pieceHeight` − 8) 对准所在格中心。
- 图集：PNG，8 位 RGBA，无动画，宽 = 32 × 块数（最多 768），高 = `pieceHeight`，文件不超过 64 KiB（65536 字节）。
- 颜色只用 `contrib/palette.hex` 的 16 色；alpha 只有 0 和 255；每块至少 8 个不透明像素；每块左下角、右下角像素透明。
- 每座岛最多 5 件奇观；免费；不写账本；不产出。
- 标题 1–24 字，简介 0–160 字，`model` 0–40 字。
- 奇观提案不带 `expectedVersion`；沿用 5 分钟过期、每人合计 3 个待确认。
- 3 个不同玩家举报且未经复核 → 自动下架，原因原文「多人举报，等待运营处理」。
- 被举报过或被下架过的奇观，拆除后图集保留 7 天，只有运营能看；其余立刻删除。
- 开关：环境变量 `TOWN_WONDERS` 去掉首尾空白后恰为 `1` 才允许提交，默认关闭。
- 错误码：`OCCUPIED`、`NOT_BUILDABLE`、`OUT_OF_BOUNDS`（沿用），`WONDER_LIMIT`、`INVALID_WONDER`、`WONDER_NOT_FOUND`、`WONDERS_CLOSED`（新增）。
- 服务器不调用任何模型；`town-core` 不读图片；`get_island` 的返回不含图片数据；任何工具返回都不回显上传的图集（`validate_wonder` 返回的拼合效果图是规格 §8 要求的，不在此限）。
- 迁移只加表、放宽约束。玩家和 AI 写的文字在网页上只用文本插值，不用 `v-html`。所有新增网页文字有中文和英文（`apps/admin` 沿用它现有的只写中文）。
- 本机环境：cargo 不在 PATH，命令前加 `export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:$PATH"`。需要数据库的测试用 `TOWN_TEST_DATABASE_URL=postgres://town:town@127.0.0.1:55432/postgres`，不要碰 `town` 库；Docker 没开时停下来告诉作者，不要自己启动 Docker Desktop。
- 端口 8080 是作者自己的开发端口；临时起的服务用完要停掉并释放端口。临时脚本和模拟接口放草稿目录，不进仓库。
- 提交说明用中文，带类型前缀，结尾加一行 `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`。不推送、不开 PR，除非作者明确要求。

## Review Focus

1. 两个互相重叠的待确认奇观提案被同时确认：只应建成一件，另一件失败并说明是哪一格，岛上不出现重叠。（测试在 Task 5）
2. AI 给的 `content` 带 `data:image/png;base64,` 前缀，或 base64 里有换行：换行应被接受，前缀应被明确拒绝，错误信息里不回显图片。（Task 4）
3. 网页拿到岛的数据后去取图集，图集恰好已被拆除或下架（404）：这件奇观应显示占位块，页面不报错、其他奇观照常显示。（Task 10）
4. 奇观把草地几乎全占满：居民应少出生或不出生，行走逻辑不能死循环。（Task 9）
5. 96 像素高的块放在最靠上的格子 (0,0)：不能被镜头边界裁掉。（Task 9）

---

### Task 1: `town-assets` 图集校验

**Files:**
- Create: `crates/town-assets/src/wonder.rs`
- Modify: `crates/town-assets/src/lib.rs`（`pub mod wonder;` 并重新导出下面的公开项）、`crates/town-assets/src/rules.rs`（把 `check_alpha`、`check_palette` 用到的逐像素判断改成 `pub(crate)` 可复用的形式）

**Interfaces:**
- Consumes: `rules::{Finding, Image}`、`PALETTE`。
- Produces:

```rust
pub type Cell = (u8, u8, u8); // 列, 行, 块号
pub const WONDER_PIECE_W: u32 = 32;
pub const WONDER_HEIGHTS: [u32; 4] = [48, 64, 80, 96];
pub const WONDER_MAX_PIECES: u32 = 24;
pub const WONDER_MAX_CELLS: usize = 128;
pub const WONDER_MAX_FILE_BYTES: usize = 64 * 1024;
pub struct WonderReport { pub findings: Vec<Finding> }
impl WonderReport {
    pub fn passed(&self) -> bool;
    pub fn to_json(&self) -> serde_json::Value; // {"kind":"wonder","passed":…,"findings":[{rule,ok,message,details,total}]}
}
pub fn validate_wonder(png: &[u8], pieces: u32, piece_height: u32, cells: &[Cell]) -> WonderReport;
/// 校验通过后返回服务器自己重新编码的 PNG（8 位 RGBA，无任何附加数据块）。
pub fn clean_atlas(png: &[u8], pieces: u32, piece_height: u32, cells: &[Cell]) -> Result<Vec<u8>, WonderReport>;
/// 解码图集（Task 2 的效果图也用它）：只接受 8 位 RGBA、非动画，声称尺寸宽超过 768 或高超过 96 时拒绝。
pub(crate) fn decode_atlas(png: &[u8]) -> Result<Image, String>;
```

规则名和顺序固定为 `file_size`、`decode`、`canvas`、`alpha`、`palette`、`coverage`、`corners`、`cells`，内容照规格 §5 的表。前三条任一失败即返回，后面的不跑。`decode` 在解码前看声称的尺寸，宽超过 768 或高超过 96 直接失败。

- [ ] **Step 1: 写失败的测试**（`wonder.rs` 的 `mod tests`）。先写一个测试辅助 `fn atlas(pieces: u32, h: u32, paint: impl Fn(u32, u32, u32) -> Option<[u8; 3]>) -> Vec<u8>`（参数是块号、块内 x、块内 y，返回该像素的颜色或透明），再写：
  - `valid_wonder_passes_all_rules`：2 块、高 96、`cells = [(3,10,0),(4,10,1)]`，`passed()` 为真，规则名顺序等于上面 8 个。
  - `file_size_over_64_kib_stops_early`：65537 字节的输入，只有一条 `file_size` 且失败。
  - `decode_rejects_declared_size_beyond_768_by_96`：声称 800×96 和 32×97 的 PNG 都在 `decode` 失败。
  - `canvas_requires_width_32_times_pieces_and_listed_height`：高 50、`pieces = 25`、宽与 `pieces` 不符，各自在 `canvas` 失败。
  - `alpha_and_palette_report_positions`：一个 alpha 128 的像素、一个 `#123456` 的像素，`details` 里有坐标，调色板那条带「最接近」。
  - `coverage_lists_pieces_with_fewer_than_8_opaque_pixels`：第 1 块只有 7 个不透明像素，`details` 指出块号 1。
  - `corners_require_transparent_bottom_corners_per_piece`：第 0 块 (0, h−1) 不透明 → 失败并指出块号。
  - `cells_rule_rejects_empty_129_duplicate_out_of_range_bad_piece_and_unused_piece`：六种输入各自失败。
  - `clean_atlas_strips_metadata_and_is_stable`：带 `tEXt` 块的合法图集，`clean_atlas` 的结果里没有 `tEXt`，且对结果再调一次得到相同字节。
- [ ] **Step 2: 确认失败** — Run: `cargo test -p town-assets wonder`，Expected: 编译失败（`wonder` 模块不存在）。
- [ ] **Step 3: 实现 `validate_wonder` 和 `clean_atlas`。** 解码用 `png` crate，缓冲上限按 768 × 96 × 4 设。
- [ ] **Step 4: 确认通过** — Run: `cargo test -p town-assets`，Expected: 全部通过，原有测试不受影响。
- [ ] **Step 5: 提交** — `git add crates/town-assets && git commit -m "feat(assets): 奇观图集的校验与重新编码"`

### Task 2: `town-assets` 效果图

**Files:**
- Create: `crates/town-assets/src/wonder_preview.rs`
- Modify: `crates/town-assets/src/lib.rs`

**Interfaces:**
- Consumes: Task 1 的 `Cell`、`decode_atlas`；`preview.rs` 里的草地颜色常量 `GRASS_A`、`GRASS_B`、`BACKDROP`（改成 `pub(crate)`）。
- Produces: `pub fn render_wonder(png: &[u8], pieces: u32, piece_height: u32, cells: &[Cell]) -> Option<Vec<u8>>`。图集不能解码或画布不符时返回 `None`。

画法：格 (列, 行) 的中心在 ((列 − 行) × 16, (列 + 行) × 8)；每个被占的格先画一块 32 × 16 的草地菱形；块按「列 + 行」从小到大、相同时按列从小到大叠上去，块的 (16, `piece_height` − 8) 对准格中心；四周留 8 像素边；整张图按整数倍最近邻放大，倍数取「最长边不超过 1024」的最大值，最多 4 倍。

- [ ] **Step 1: 写失败的测试**
  - `single_cell_is_scaled_4x`：1 格、高 48，输出宽 = (32 + 16) × 4。
  - `output_never_exceeds_1024`：128 格排成一条斜线，输出最长边 ≤ 1024。
  - `front_piece_covers_back_piece`：(5,5) 放全红的块、(6,6) 放全蓝的块，取两块重叠处的一个像素，应为蓝。
  - `undecodable_input_returns_none`。
- [ ] **Step 2: 确认失败** — Run: `cargo test -p town-assets wonder_preview`，Expected: 编译失败。
- [ ] **Step 3: 实现 `render_wonder`。**
- [ ] **Step 4: 确认通过** — Run: `cargo test -p town-assets`，Expected: PASS。
- [ ] **Step 5: 提交** — `git add crates/town-assets && git commit -m "feat(assets): 奇观的拼合效果图"`

### Task 3: `town-core` 规则、事件与回放

**Files:**
- Create: `crates/town-core/src/wonder.rs`
- Modify: `crates/town-core/src/lib.rs`（`pub mod wonder;`、`RuleError` 加三种及其 `code()` 和说明）、`crates/town-core/src/island.rs`（`IslandState.wonders`、`IslandState::new`、建造检查、`EventPayload` 两种及 `kind()`）、`crates/town-core/src/design.rs`（`move` 目标格、`river` 每一格）、`crates/town-core/src/replay.rs`（折叠、`StoredEvent` 能读这两种）
- Modify（保持整个仓库能编译）: `crates/town-tools/src/tools.rs` 测试里的 `every_event()`；`apps/web/src/events.ts` 的 `describeEvent` 和 `apps/web/src/locales/history.ts`（中英文各加「建成了一件奇观」「拆除了一件奇观」，带标题的写法在 Task 12）；`apps/web/src/generated/`（重新生成并提交）

**Interfaces:**
- Produces:

```rust
// town_core::wonder
pub const MAX_CELLS: usize = 128;
pub const MAX_PIECES: u8 = 24;
pub const LIMIT: usize = 5;
pub type Cell = (u8, u8, u8); // 列, 行, 块号
/// 不导出 TS 类型：网页用的是接口返回的形状（见 Task 9 的 `Wonder`），避免重名。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wonder { pub id: i64, pub cells: Vec<Cell> }

impl IslandState {
    pub fn wonder_at(&self, x: u8, y: u8) -> Option<&Wonder>;
    /// 这格有建筑或奇观。
    pub fn occupied(&self, x: u8, y: u8) -> bool;
    /// 成功时改动状态并返回要写的事件：有 replaces 时先 WonderRemoved 再 WonderPlaced。失败时状态不变。
    pub fn place_wonder(&mut self, id: i64, pieces: u8, cells: &[Cell], replaces: Option<i64>)
        -> Result<Vec<EventPayload>, ActionError>;
    pub fn remove_wonder(&mut self, id: i64) -> Result<EventPayload, RuleError>;
}
// island.rs
pub struct IslandState { /* 现有字段 */ pub wonders: Vec<Wonder> }
EventPayload::WonderPlaced { #[ts(type = "number")] wonder_id: i64, cells: Vec<Cell> }  // kind() = "wonder_placed"
EventPayload::WonderRemoved { #[ts(type = "number")] wonder_id: i64 }                    // kind() = "wonder_removed"
// lib.rs
RuleError::WonderLimit      // code "WONDER_LIMIT"
RuleError::InvalidWonder    // code "INVALID_WONDER"
RuleError::WonderNotFound   // code "WONDER_NOT_FOUND"
```

`place_wonder` 的检查顺序：`replaces` 指的那件必须存在（否则 `WonderNotFound`），先当它已拆掉；`pieces` 在 1–24、格数在 1–128、格子不重复、块号小于 `pieces`（否则 `InvalidWonder`，`index: None`）；现有奇观少于 5 件（否则 `WonderLimit`）；逐格检查，出错时 `index` 是那一格在 `cells` 里的序号：越界 `OutOfBounds`、不是草地 `NotBuildable`、有建筑或别的奇观 `Occupied`。建造被奇观占的格子、`move` 的目标格、`river` 的格子都改用 `occupied`；`pave` 不变。回放里 `WonderPlaced` 直接加入、`WonderRemoved` 直接移除，都不做检查（和 `Built` 一致）。

- [ ] **Step 1: 写失败的测试**（`wonder.rs` 和 `replay.rs` 的 `mod tests`）
  - `place_requires_free_grass_cells`：一格是海 → `NotBuildable` 且 `index == Some(1)`；一格有建筑 → `Occupied`；一格属于另一件奇观 → `Occupied`；`(40, 3, 0)` → `OutOfBounds`。
  - `place_rejects_empty_129_cells_duplicates_and_bad_piece`：四种都得到 `InvalidWonder`。
  - `sixth_wonder_hits_limit`。
  - `replaces_frees_old_cells_and_the_limit_slot`：已有 5 件，用其中一件的格子并带 `replaces` → `Ok`，返回 `[WonderRemoved{…}, WonderPlaced{…}]`，状态里仍是 5 件。
  - `replaces_missing_is_not_found`、`failed_place_leaves_state_unchanged`。
  - `build_on_wonder_cell_is_occupied`（走 `simulate`）、`move_onto_wonder_and_river_under_wonder_are_refused`、`pave_under_wonder_is_allowed`。
  - `replay_folds_wonder_events`：建成 → 有；拆除 → 没有；替换 → 只剩新的。
  - `stored_event_reads_wonder_events`：`{"type":"wonder_placed","wonder_id":7,"cells":[[3,10,0]]}` 和 `{"type":"wonder_removed","wonder_id":7}` 都能读成 `StoredEvent`。
- [ ] **Step 2: 确认失败** — Run: `cargo test -p town-core wonder`，Expected: 编译失败。
- [ ] **Step 3: 实现上面的接口。**
- [ ] **Step 4: 补上被新事件打破的地方**：`every_event()` 加两种；`describeEvent` 加两个分支和四条文案。
- [ ] **Step 5: 确认通过并重新生成类型** — Run: `just fmt-check clippy test web-check`，Expected: 全部通过；`git status` 显示 `apps/web/src/generated/EventPayload.ts` 有更新，没有别的生成文件变化。
- [ ] **Step 6: 提交** — `git add -A crates apps/web/src && git commit -m "feat(core): 奇观的占格规则、建成与拆除事件、回放折叠"`

### Task 4: 服务端：迁移、开关、提交提案

**Files:**
- Create: `crates/town-server/migrations/0025_wonders.sql`、`crates/town-server/src/wonders.rs`、`crates/town-server/src/commands/wonder.rs`（本任务只放预演；它要用 `commands` 模块里不公开的函数，所以放在这里，写法照 `commands/design.rs` 的 `use super::*`）、`crates/town-server/tests/wonders.rs`
- Modify: `crates/town-server/Cargo.toml`（`town-assets` 从 `[dev-dependencies]` 挪到 `[dependencies]`）、`crates/town-server/src/lib.rs`（`mod wonders`、`AppState.wonders_open`、`prepare()`、测试里的两处 `AppState` 字面量）、`crates/town-server/src/main.rs`（读开关并打一行启动日志）、`crates/town-server/src/proposals.rs`（`Body::Wonder`、`kind()`、`create` 里的分支、`strip_content`、`set_status`）、`crates/town-server/src/agent.rs`（`revoke_connection` 清正文的那句）、`crates/town-server/src/artifacts.rs`（`purge_drafts`）、`crates/town-server/src/commands.rs`（`mod wonder;`、`load_island` 读入奇观）、`crates/town-server/src/error.rs`（见下）、`crates/town-server/tests/common/mod.rs`（`pub async fn setup_wonders() -> Env`，开关打开）
- Modify（部署）: `deploy/compose.yaml`、`deploy/swarm/stack.yml`、`deploy/env.example`、`docs/deploy.md`（新增一节「奇观（可选）」：变量含义；先在开关关闭的状态下发完新版本再打开；打开后不支持退回没有奇观的旧版本）

**Interfaces:**
- Consumes: Task 1 `clean_atlas`、`WonderReport`；Task 3 `IslandState::place_wonder`、`Wonder`。
- Produces:

```sql
CREATE TABLE wonders (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    island_id BIGINT NOT NULL REFERENCES islands(id) ON DELETE CASCADE,
    author_id BIGINT NOT NULL REFERENCES players(id),
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    model TEXT NOT NULL,
    pieces SMALLINT NOT NULL,
    piece_height SMALLINT NOT NULL,
    cells JSONB NOT NULL,              -- [[列,行,块号],…]
    atlas BYTEA,                       -- NULL：图片已删除
    removed_at TIMESTAMPTZ,            -- NULL：还在岛上
    purge_after TIMESTAMPTZ,           -- 拆除后图片保留到何时
    hidden_at TIMESTAMPTZ,
    hidden_reason TEXT,
    reviewed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX wonders_on_island ON wonders (island_id) WHERE removed_at IS NULL;
CREATE TABLE wonder_reports (
    wonder_id BIGINT NOT NULL REFERENCES wonders(id) ON DELETE CASCADE,
    reporter_id BIGINT NOT NULL REFERENCES players(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (wonder_id, reporter_id)
);
```

同一个迁移里还要：`proposals_kind_check` 加 `'wonder'`；给仍带正文的奇观提案建一个和 `proposals_artifact_content` 同样的部分索引；`admin_actions_action_check` 加 `'restore'`（Task 7 用）。

```rust
// lib.rs
pub struct AppState { /* … */ pub wonders_open: bool }
pub fn wonders_open_from(lookup: impl Fn(&str) -> Option<String>) -> bool; // 仅当 TOWN_WONDERS 去空白后为 "1"
// wonders.rs
pub struct Draft {
    pub island_id: i64, pub title: String, pub description: String, pub model: String,
    pub pieces: u32, pub piece_height: u32, pub atlas: Vec<u8>, // 已清洗的 PNG
    pub cells: Vec<town_core::wonder::Cell>, pub replaces: Option<i64>,
}
/// 清洗文字、解码 base64、校验并重新编码图集。
pub fn sanitize(island_id: i64, title: &str, description: &str, model: &str, pieces: u32,
    piece_height: u32, content: &str, cells: &[town_core::wonder::Cell], replaces: Option<i64>) -> ApiResult<Draft>;
// commands/wonder.rs
/// 不加锁、不写库的预演；返回 {"cells":n,"pieces":n,"bytes":n,"replacesTitle":string|null}。
pub async fn preview(conn: &mut PgConnection, world_id: i64, player: &Player, draft: &crate::wonders::Draft) -> ApiResult<Value>;
```

提案体（`Body::Wonder`，和其他种类一样 camelCase、拒绝未知字段）：`islandId`、`title`、`description`（可省，默认空）、`model`（可省，默认空）、`pieces`、`pieceHeight`、`content`、`cells`、`replaces`（可省）。存库的 payload 是清洗后的：文字去首尾空白，`content` 换成清洗后图集的 base64。

要点：
- `content` 去掉首尾空白和中间的换行后按标准 base64 解码，有没有 `=` 填充都接受；以 `data:` 开头时返回 `INVALID_WONDER`，说明「content 只要 base64 本体，不要 data: 前缀」。
- 校验不通过返回 422 `INVALID_WONDER`，响应体多一个 `report` 字段（`WonderReport::to_json()`）。`ApiError` 现在没有附加字段，给它加一个可选的 `extra: Option<Value>`，序列化时并入响应体。
- 文字不合规沿用现有的 `INVALID_TEXT`。开关关闭返回 403 `WONDERS_CLOSED`。岛不是自己的沿用 `ApiError::not_owner()`。账号被冻结沿用 `ensure_not_frozen`。
- 提案格式错误的提示照 `ARTIFACT_FORMAT_HINT` 的做法另写一条固定文字，不回显内容。
- 四处清正文的地方（`strip_content`、`set_status`、`revoke_connection`、`purge_drafts`）都把 `kind = 'artifact'` 扩成两种。
- `Body::command()` 是穷尽匹配，本任务就要给奇观加上分支：返回 `{"type":"place_wonder","islandId","title","description","model","pieces","pieceHeight","content","cells","replaces"}`。执行这条命令的代码在 Task 5，所以本任务结束时确认一个奇观提案还会失败，本任务的测试不做确认。
- `load_island` 读 `SELECT id, cells FROM wonders WHERE island_id = $1 AND removed_at IS NULL ORDER BY id` 填进 `state.wonders`。

- [ ] **Step 1: 写失败的测试**（`tests/wonders.rs`，每个测试 `#[ignore = "需要 PostgreSQL"]`，辅助函数照 `tests/artifacts.rs` 的 `token`、`propose`、`propose_ok`、`confirm`；另写 `fn atlas_b64(pieces: u32, h: u32) -> String` 生成一张合规图集，`fn wonder(island: &Value, cells: Value) -> Value` 生成提案体）
  - `proposal_is_refused_while_switch_is_off`：用 `setup()` → 403 `WONDERS_CLOSED`。
  - `valid_proposal_returns_preview_without_content`：`preview == {"cells":2,"pieces":2,"bytes":<n>,"replacesTitle":null}`；响应里没有 `content`；岛主会话读 `/api/v1/proposals` 能看到 `payload.content`；AI 凭据读这条提案看不到。
  - `invalid_image_and_text_are_rejected`：一个调色板外的像素 → 422 `INVALID_WONDER` 且 `body["report"]["passed"] == false`；标题 25 个字 → `INVALID_TEXT`。
  - `base64_with_newlines_is_accepted_and_data_url_prefix_is_refused`：错误信息里不含图集的任何片段。
  - `occupied_sea_and_foreign_island_are_refused_at_submit`：`OCCUPIED` 且 `index` 是那一格的序号；`NOT_BUILDABLE`；别人的岛 → 状态码和错误码与 `ApiError::not_owner()` 相同。
  - `content_is_removed_when_proposal_is_rejected_expired_or_revoked`：三条路之后库里 `payload ? 'content'` 都为假。
  - `lib.rs` 单元测试 `wonders_switch_reads_exactly_1`：`"1"`、`" 1 "` 为真；`"true"`、`""`、缺失为假。
- [ ] **Step 2: 确认失败** — Run: `TOWN_TEST_DATABASE_URL=postgres://town:town@127.0.0.1:55432/postgres cargo test -p town-server --test wonders -- --include-ignored`，Expected: 编译失败或全部失败。
- [ ] **Step 3: 写迁移，实现开关、`sanitize`、`preview`、提案分支和四处清理。**
- [ ] **Step 4: 确认通过** — 同上命令加 `cargo test -p town-server --lib`，Expected: PASS；再跑 `cargo test -p town-server --test artifacts --test m4 -- --include-ignored`，Expected: 原有提案测试不受影响。
- [ ] **Step 5: 更新部署文件和 `docs/deploy.md`，提交** — `git add -A && git commit -m "feat(server): 奇观的存储、开关和提案提交"`

### Task 5: 服务端：确认建成与读取

**Files:**
- Modify: `crates/town-server/src/commands/wonder.rs`（加 `place`）、`crates/town-server/src/commands.rs`（`Command::PlaceWonder`、`run` 里的分派）、`crates/town-server/src/wonders.rs`（读取函数、图集接口）、`crates/town-server/src/api.rs`（路由、`island_json` 加 `wonders`、`atSeq` 分支、岛史接口带标题）、`crates/town-server/tests/wonders.rs`

**Interfaces:**
- Consumes: Task 4 的 `Draft`、`sanitize`、表结构；Task 3 的规则。
- Produces:
  - 命令 `{"type":"place_wonder","islandId","title","description","model","pieces","pieceHeight","content","cells","replaces"}`。只有幂等键以 `PROPOSAL_KEY_PREFIX` 开头时才接受；从 `/api/v1/commands` 直接来的返回 400「奇观只能通过 AI 提案提交」。
  - `commands::wonder::place(tx, state, player, command_id, draft: Draft) -> ApiResult<(Value, Changed)>`，结果 `{"wonderId":…,"version":…,"replaced":…|null}`。
  - `wonders::retire(tx: &mut PgConnection, wonder_id: i64) -> ApiResult<()>`：本任务里是「`removed_at = now()`，图集立刻清空」；Task 6 改成带保留期。
  - `GET /api/v1/islands/{id}` 的 `wonders`：`[{"id","title","description","model","pieces","pieceHeight","cells","state"}]`，`state` 为 `live`、`hidden` 或 `removed`；`hidden` 时三段文字换成现有的占位文字「（内容已隐藏）」，岛主自己看时多一个 `hiddenReason`。带 `atSeq` 时格子取回放出的状态，其余取表里现在的值。
  - `GET /api/v1/wonders/{id}/atlas.png`（`Viewer`，访客可读）：200 `image/png`，头 `Cache-Control: no-cache`、`ETag: "w<id>"`、`X-Content-Type-Options: nosniff`；`If-None-Match` 相符返回 304；已拆除、已下架、图片已删或不在本世界返回 404 `WONDER_NOT_FOUND`。
  - `GET /api/v1/islands/{id}/events`：`wonder_placed` 和 `wonder_removed` 两种事件的 payload 里多一个 `title`（被下架时为占位文字）。

`place` 的顺序：锁岛 → 是岛主 → 锁成员行并检查没被冻结（顺序照 `commands/design.rs` 的 `execute`）→ 开关打开 → 重新 `sanitize` → 先插入 `wonders` 行拿到编号 → `state.place_wonder(编号, …)`，失败时用现有的 `rule_error` 转成响应并带上 `index` → 有 `replaces` 时对旧的那件调 `retire` → `write_events` → 返回。不查 `expectedVersion`，不写账本。

- [ ] **Step 1: 写失败的测试**（接着写在 `tests/wonders.rs`）
  - `confirm_builds_wonder_bumps_version_and_writes_event`：版本号加一；岛的 JSON 里 `wonders[0].state == "live"` 且格子一致；余额不变；`ledger` 行数不变；岛史多一条 `wonder_placed` 且带 `title`。
  - `confirm_succeeds_after_unrelated_version_bump`：提交后先在别处建一栋房子再确认 → 成功。
  - `confirm_fails_when_a_cell_was_built_on`：提交后在其中一格建房再确认 → `OCCUPIED` 且带 `index`，提案状态 `failed`，岛上没有奇观。
  - `two_overlapping_proposals_confirmed_together_build_exactly_one`：两个提案共用一格，`tokio::join!` 同时确认 → 恰好一个 200，另一个 `OCCUPIED`，`wonders` 表里只有一行在岛上。
  - `replaces_swaps_wonders_and_writes_two_events`；`replaces_unknown_or_foreign_wonder_is_not_found`。
  - `sixth_wonder_is_refused`（`WONDER_LIMIT`）；`frozen_owner_cannot_confirm`；`place_wonder_is_refused_on_commands_endpoint`。
  - `guest_reads_wonders_and_atlas`：不带 cookie 读岛能看到 `wonders`；图集 200 且三个响应头正确；带 `If-None-Match` 得 304。
  - `building_moving_and_river_on_wonder_cells_are_refused_and_paving_is_allowed`。
  - `replay_lists_wonders_as_of_seq`：建成前的 `atSeq` 没有奇观，建成后的有。
  - `island_json_carries_no_image_data`：响应文本里不含图集 base64 的前 40 个字符，也没有名为 `content` 或 `atlas` 的键。
- [ ] **Step 2: 确认失败** — Run: `TOWN_TEST_DATABASE_URL=… cargo test -p town-server --test wonders -- --include-ignored`，Expected: 新测试失败。
- [ ] **Step 3: 实现命令、读取和图集接口。**
- [ ] **Step 4: 确认通过** — 同上命令，Expected: PASS；再跑 `cargo test -p town-server --test guest --test m2 --test m4 -- --include-ignored`，Expected: PASS。
- [ ] **Step 5: 提交** — `git add -A && git commit -m "feat(server): 确认后建成奇观，访客可读奇观与图集"`

### Task 6: 服务端：拆除、举报、保留与清除

**Files:**
- Modify: `crates/town-server/src/commands.rs`（`Command::RemoveWonder`、`Command::ReportWonder`）、`crates/town-server/src/commands/wonder.rs`、`crates/town-server/src/wonders.rs`（`retire` 改成带保留期、`purge`）、`crates/town-server/src/lib.rs`（`pub use` 导出清除函数）、`crates/town-server/src/main.rs`（现有 60 秒循环里顺带调用）、`crates/town-server/tests/wonders.rs`

**Interfaces:**
- Consumes: Task 5 的 `retire`、`place`。
- Produces:
  - 命令 `{"type":"remove_wonder","islandId","wonderId"}`：岛主本人，检查冻结（同 `redesign`），写 `wonder_removed`，结果 `{"version":…}`。
  - 命令 `{"type":"report_wonder","wonderId"}`：本世界任何登录成员，作者自己除外（400「不能举报自己的奇观」）；已拆除或不存在 → 404 `WONDER_NOT_FOUND`；重复举报成功但不重复计数；结果 `{"reported":true}`。举报后不同举报人数 ≥ 3、且 `reviewed_at` 和 `hidden_at` 都为空时，置 `hidden_at = now()`、`hidden_reason = '多人举报，等待运营处理'`。命令返回的 `Changed` 带上这座岛和它当前的版本号，让在线页面刷新。
  - `retire`：置 `removed_at = now()`。若这件奇观有举报记录、或 `hidden_at` 不为空、或 `reviewed_at` 不为空，置 `purge_after = now() + interval '7 days'` 并保留图集；否则图集立刻清空。
  - `pub async fn purge_wonders(pool: &PgPool) -> sqlx::Result<u64>`：清空 `purge_after <= now()` 且图集还在的行，返回行数。

- [ ] **Step 1: 写失败的测试**
  - `owner_removes_unreported_wonder_and_image_is_deleted_at_once`：公开图集 404；库里 `atlas IS NULL`；那些格子可以建房；岛史多一条 `wonder_removed`；回放到拆除前，这件的 `state == "removed"`。
  - `removing_a_reported_wonder_keeps_image_for_seven_days_then_purges`：拆除后公开图集 404，库里图集还在，`purge_after` 在 6 天 23 小时到 7 天 1 小时之后；把 `purge_after` 改到过去再调 `purge_wonders` → 返回 1，图集为空。
  - `non_owner_cannot_remove`、`frozen_owner_cannot_remove`。
  - `third_distinct_report_hides_the_wonder`：前两人举报后仍是 `live`；其中一人再举报一次不变；第三人举报后，访客看到 `state == "hidden"`、三段文字是占位文字、图集 404；岛主看到 `hiddenReason == "多人举报，等待运营处理"`。
  - `author_cannot_report_own_wonder`、`guest_cannot_report`（401）。
  - `agent_token_cannot_remove_or_report`：用带提案权限的 AI 凭据调这两条命令都被拒，奇观还在、举报数不变。
- [ ] **Step 2: 确认失败** — Run: 同 Task 5 的命令，Expected: 新测试失败。
- [ ] **Step 3: 实现。**
- [ ] **Step 4: 确认通过** — 同上，Expected: PASS。
- [ ] **Step 5: 提交** — `git commit -am "feat(server): 奇观的拆除、举报、自动隐藏和图片保留期"`

### Task 7: 服务端：运营后台接口

**Files:**
- Create: `crates/town-server/src/admin/wonders.rs`、`crates/town-server/tests/admin_wonders.rs`
- Modify: `crates/town-server/src/admin/mod.rs`（路由）、`crates/town-server/src/admin/actions.rs`（`ActionBody::Takedown`、`ActionBody::Restore`）

**Interfaces:**
- Consumes: Task 2 `render_wonder`；Task 4 的表；现有的 `Admin`、`Operator` 提取器和 `admin_actions`。
- Produces:
  - `GET /admin/v1/wonders?filter=all|reported|hidden&before=<编号>`（两种角色都能看），每页 50，新的在前：`{"wonders":[{"id","islandId","owner":{"id","nickname"},"title","description","model","pieces","cells":<格数>,"reports":<举报人数>,"state","hiddenReason","reviewed":bool,"createdAt","removedAt","purgeAfter"}],"nextBefore"}`。已拆除的只在图集还没清掉时出现。
  - `GET /admin/v1/wonders/{id}/preview.png`（两种角色都能看）：存着的图集经 `render_wonder` 的结果；图集已清掉返回 404。
  - `POST /admin/v1/actions`（只限 `operator`，沿用 `Idempotency-Key` 和 1–500 字的 `reason`）新增两种：
    - `{"type":"takedown","wonderId","reason"}`：对在岛上的奇观，置 `hidden_at = COALESCE(hidden_at, now())`、`hidden_reason = reason`、`reviewed_at = now()`。已经被运营下架过（`hidden_at` 和 `reviewed_at` 都不为空）→ 409 `ALREADY_HIDDEN`。
    - `{"type":"restore","wonderId","reason"}`：清空 `hidden_at`、`hidden_reason`，置 `reviewed_at = now()`。没被下架 → 409 `NOT_HIDDEN`。
    - 已拆除或不存在 → 404 `WONDER_NOT_FOUND`。处置记录的 `action` 分别是 `takedown`、`restore`，`target_player_id` 是奇观作者，`payload` 是 `{"wonderId","islandId","title"}`。
  - 下架或恢复提交后，用现有的 `notify_islands` 发一条这座岛当前版本号的通知。

- [ ] **Step 1: 写失败的测试**（辅助函数照 `tests/admin.rs`）
  - `operator_takes_down_and_restores_with_audit_rows`：两次处置后 `/admin/v1/actions` 多两条，类型和 payload 正确；下架后公开接口表现同 Task 6 的隐藏；恢复后图片和文字回来。
  - `restored_wonder_is_not_auto_hidden_again`：恢复后第四个人举报，仍是 `live`。
  - `viewer_role_cannot_take_down`（403 `ADMIN_FORBIDDEN`）；`takedown_twice_conflicts`；`restore_of_visible_wonder_conflicts`。
  - `list_filters_and_pages`：`reported` 只含有举报的，`hidden` 只含被下架的，`before` 翻页不重不漏。
  - `preview_png_serves_hidden_and_retained_removed_wonders_and_404s_after_purge`。
  - `takedown_notifies_open_pages`：岛主开着的事件流收到一条 `island` 事件，版本号等于当前版本。
- [ ] **Step 2: 确认失败** — Run: `TOWN_TEST_DATABASE_URL=… cargo test -p town-server --test admin_wonders -- --include-ignored`，Expected: 失败。
- [ ] **Step 3: 实现。** `actions::execute` 现在假定处置对象是玩家并先锁成员行；奇观的两种处置以作者为对象走同一把锁，再锁奇观行。
- [ ] **Step 4: 确认通过** — 同上加 `--test admin`，Expected: PASS。
- [ ] **Step 5: 提交** — `git add -A && git commit -m "feat(admin): 后台查看奇观、下架与恢复"`

### Task 8: MCP 工具

**Files:**
- Create: `crates/town-tools/src/wonder.rs`、`crates/town-tools/src/wonder_guide.md`
- Modify: `crates/town-tools/src/lib.rs`、`crates/town-tools/src/tools.rs`（三个工具、参数结构、工具数量断言 14 → 17）、`crates/town-server/tests/remote_mcp.rs`（若断言了工具数量或名单）、`docs/connect-ai.md`（工具表加三行，加一小节「让 AI 造一件奇观」）

**Interfaces:**
- Consumes: Task 1、2 的校验与效果图；Task 4 的提案体。
- Produces: 三个工具。
  - `get_wonder_guide`：无参数，返回 `wonder_guide.md` 的全文，其中 `{{PALETTE}}` 换成 16 个色值（做法同 `asset_guide_text`）。
  - `validate_wonder`：参数 `pngBase64`、`pieces`、`pieceHeight`、`cells`。返回报告的 JSON 文本块；图集能解码时再附效果图的图片块。只在本地计算。输入解码后超过 64 KiB 返回错误 `ASSET_TOO_LARGE`。
  - `propose_wonder`：参数 `islandId`、`title`、`description`（可省）、`model`（可省）、`pieces`、`pieceHeight`、`pngBase64`、`cells`、`replaces`（可省）。先在本地跑一遍校验，不通过就直接返回报告、不请求服务器；通过后以 `{"kind":"wonder",…,"content":<pngBase64>}` 调 `client.propose`。返回里不得出现图片内容（照 `redact_artifact` 的做法）。说明文字里要有：只能提交到玩家自己的岛；建成后所有能看到这座岛的人都能看到，请提醒玩家检查隐私和版权；你不能确认、拆除、举报或恢复奇观。

`wonder_guide.md` 必须写明：Global Constraints 里的全部画布数值；`cells` 每项是 `[列, 行, 块号]`；列加一，屏幕上向右 16、向下 8，行加一，向左 16、向下 8；每块画布最下面 16 行是这一格的菱形；怎样从 `get_island` 的 `terrain`、`buildings`、`wonders` 找出空的草地格；把整张大图切成块的做法（一格的块是以格中心为准、宽 32 的一条竖带，相邻格的竖带各重叠 16 像素，重叠处的像素只画进更靠前、即「列 + 行」更大的那一格）；建议步骤（`get_me` → `get_island` → 设计 → `validate_wonder` 看效果图并改到通过 → `propose_wonder` → 请玩家去网页确认）；常见错误（底色没抠掉、用了调色板外的颜色、半透明边缘）。

- [ ] **Step 1: 写失败的测试**（`tools.rs` 的 `mod tests`）
  - 工具数量断言改成 17，名单里有三个新名字，仍然没有名字含 `publish`、`withdraw`、`confirm`、`reject`。
  - `wonder_guide_states_every_limit`：文本含 `128`、`24`、`64 KiB`、`48`、`64`、`80`、`96` 和 16 个色值。
  - `validate_wonder_returns_report_and_preview_image`：合规输入 → 两个内容块，第一个的 `passed` 为真，第二个是 PNG。
  - `validate_wonder_reports_failure_without_image_when_undecodable`。
  - `propose_wonder_stops_locally_on_invalid_atlas`：不通过时没有发出任何请求。
  - `propose_wonder_never_echoes_content`：服务器回了带 `content` 的响应，工具结果里也没有。
  - `limits_match_between_assets_and_core`：`town_assets::WONDER_MAX_CELLS == town_core::wonder::MAX_CELLS`，`town_assets::WONDER_MAX_PIECES == u32::from(town_core::wonder::MAX_PIECES)`。
- [ ] **Step 2: 确认失败** — Run: `cargo test -p town-tools`，Expected: 新测试失败。
- [ ] **Step 3: 写指南，实现三个工具。**
- [ ] **Step 4: 确认通过** — Run: `cargo test -p town-tools && TOWN_TEST_DATABASE_URL=… cargo test -p town-server --test remote_mcp -- --include-ignored`，Expected: PASS。
- [ ] **Step 5: 更新 `docs/connect-ai.md`，提交** — `git add -A && git commit -m "feat(tools): AI 造奇观的指南、自查和提交三个工具"`

### Task 9: 网页：数据、占格、顶部余量、同版本通知

**Files:**
- Create: `apps/web/src/wonders.ts`、`apps/web/src/wonders.test.ts`
- Modify: `apps/web/src/api.ts`、`apps/web/src/iso.ts`、`apps/web/src/walking.ts`、`apps/web/src/residents.ts`、`apps/web/src/ResidentLayer.ts`、`apps/web/src/IslandScene.ts`（`SceneView.wonders`、`occupied()`）、`apps/web/src/SceneryLayer.ts`、`apps/web/src/GroundWeatherLayer.ts`、`apps/web/src/design.ts`（`previewDesign`）、`apps/web/src/stream.ts`、`apps/web/src/components/IslandView.vue`、`apps/web/src/components/GuestView.vue`，以及对应的 `*.test.ts`

**Interfaces:**
- Consumes: Task 3 更新过的 `EventPayload` 生成类型；Task 5 的岛 JSON 和图集地址；Task 6 的两条命令。
- Produces:

```ts
// api.ts
export type WonderCell = [number, number, number]
export interface Wonder { id: number; title: string; description: string; model: string; pieces: number; pieceHeight: number; cells: WonderCell[]; state: 'live' | 'hidden' | 'removed'; hiddenReason?: string }
export interface Island { /* … */ wonders?: Wonder[] }
export const wonderAtlasUrl = (id: number) => `/api/v1/wonders/${id}/atlas.png`
// api 对象加 removeWonder(islandId, wonderId) 和 reportWonder(wonderId)，都走 /api/v1/commands

// wonders.ts
export interface SceneWonder { key: string; pieces: number; pieceHeight: number; cells: WonderCell[]; state: Wonder['state']; ghost: boolean; atlas: string }
export function wonderTiles(wonders: { cells: WonderCell[] }[]): { x: number; y: number }[]
export function wonderAt<T extends { cells: WonderCell[] }>(wonders: T[], x: number, y: number): T | undefined
export function builtWonders(island: Pick<Island, 'wonders'>): SceneWonder[]   // key = `wonder-${id}`，atlas = wonderAtlasUrl(id)
export function wonderLayoutKey(islandId: number | null, wonders: SceneWonder[]): string
export function pieceOriginY(pieceHeight: number): number                       // (pieceHeight - 8) / pieceHeight
// IslandScene.ts
export interface SceneView { /* … */ wonders?: SceneWonder[] }
```

要点：
- 占格只算已建成的奇观（`ghost` 为假）的格子。下面每一处都要把它们当成被占：`Walks` 的 `blocked`、`placeResidents` 的 `occupied`、`ResidentLayer` 的 `layout` 键、`IslandScene.occupied()`、`SceneryLayer.sync`、`GroundWeatherLayer.sync`、`previewDesign`（`move` 的目标格和 `river`）。`Walks` 构造函数和 `placeResidents` 各加一个末位参数 `blocked: { x: number; y: number }[] = []`。
- `iso.ts`：`ORIGIN_Y` 从 16 改成 80（格 (0,0) 的中心在 `ORIGIN_Y + 8`，96 高的块从中心往上占 88 像素），`WORLD_H` 改成 `MAP_SIZE * TILE_H + 96`。
- 现在 `VersionTracker.accept` 只认更高的版本号。改成：版本号等于当前版本的 `island` 通知也要重新读岛，更低的照旧忽略。（举报触发的自动隐藏和运营下架都不改变版本号。）
- `IslandView.vue` 和 `GuestView.vue` 的 `sceneView` 带上 `wonders: builtWonders(view)`。

- [ ] **Step 1: 写失败的测试**
  - `wonders.test.ts`：`wonderTiles` 展平格子；`wonderAt` 按格找到所属奇观、找不到返回 `undefined`；`wonderLayoutKey` 在格子、状态或岛变了时变化，对象重建但内容相同时不变；`pieceOriginY(96) === 88 / 96`。
  - `walking.test.ts`：`residents never step onto wonder tiles`（走 200 步，没有人站到被占的格）。
  - `residents.test.ts`：`no resident spawns on a wonder tile`；`nobody spawns and nothing hangs when wonders cover all free land`（把所有空草地都传进 `blocked`，返回空且在 1 秒内结束）。
  - `design.test.ts`：`move onto a wonder tile and river under a wonder are refused`，写法照现有的被建筑占用的用例。
  - `iso.test.ts`：`a 96px piece on tile (0,0) stays inside the world`：`tileToScreen(0, 0).sy - 88 >= 0`，且 `WORLD_H` 容得下最下一格。
  - `stream.test.ts`：`a notice with the current version reloads, an older one does not`。
- [ ] **Step 2: 确认失败** — Run: `cd apps/web && npm test`，Expected: 新测试失败。
- [ ] **Step 3: 实现。**
- [ ] **Step 4: 确认通过** — Run: `just web-check`，Expected: 测试和构建都通过。
- [ ] **Step 5: 提交** — `git add -A apps/web && git commit -m "feat(web): 奇观的数据类型与占格，世界顶部留够余量"`

### Task 10: 网页：奇观图层

**Files:**
- Create: `apps/web/src/WonderLayer.ts`
- Modify: `apps/web/src/wonders.ts`、`apps/web/src/wonders.test.ts`、`apps/web/src/IslandScene.ts`（创建图层、在 `redraw` 里 `sync`、点击分发）、`apps/web/src/components/IslandMap.vue`

**Interfaces:**
- Consumes: Task 9 的 `SceneWonder`、`wonderLayoutKey`、`pieceOriginY`、`SceneView.wonders`。
- Produces:

```ts
// wonders.ts
export interface PieceSprite { x: number; y: number; frame: number; depth: number }
export function pieceSprites(w: SceneWonder): PieceSprite[]                    // 按 depth 从小到大；depth = 10 + x + y
export function texturesToDrop(loaded: string[], wanted: string[]): string[]  // loaded 里以 'wonder-' 开头且不在 wanted 里的
/** 这件奇观现在该画占位块：贴图还没到或加载失败、state 不是 live、或 atlas 为空。 */
export function usesPlaceholder(w: SceneWonder, ready: ReadonlySet<string>): boolean
// WonderLayer.ts
export class WonderLayer { constructor(scene: Phaser.Scene); sync(view: SceneView): void }
```

要点：
- 只在 `wonderLayoutKey` 变化时重建。不要放进 `drawObjects`：那里每秒整体重画一次。
- 贴图键就是 `SceneWonder.key`，运行时按帧宽 32、帧高 `pieceHeight` 加载成精灵表。`atlas` 是 `data:` 地址时直接从 base64 建贴图，否则按地址加载。
- 每块的位置和建筑一样取格中心（`px = round(cx)`、`py = round(top + TILE_H / 2)`），原点 `(0.5, pieceOriginY(h))`，深度 `10 + x + y`。`ghost` 为真时透明度 0.5。
- 贴图还没到、加载失败、`state` 是 `hidden` 或 `removed`、或 `atlas` 为空时，每格画一块代码里画的中性灰色占位块，深度规则相同。一件加载失败不影响别的。
- 每次重建后释放 `texturesToDrop` 给出的贴图（切到别的岛时旧贴图不能留着）。
- 回放时照常画。
- 点击沿用按地面格子的判断：`IslandMap.vue` 现有的 `tile` 事件不变，由 Task 12 在外层用 `wonderAt` 判断。本任务不加新的点击事件。

- [ ] **Step 1: 写失败的测试**（`wonders.test.ts`）
  - `pieceSprites sorts back to front and carries the piece index as frame`。
  - `texturesToDrop keeps wanted keys and never touches non-wonder textures`。
  - `usesPlaceholder is true while loading, after a failed load, and for hidden or removed wonders`。
- [ ] **Step 2: 确认失败** — Run: `cd apps/web && npm test -- wonders`，Expected: 失败。
- [ ] **Step 3: 实现三个纯函数和 `WonderLayer`，接进 `IslandScene`。**
- [ ] **Step 4: 确认通过** — Run: `just web-check`，Expected: PASS。
- [ ] **Step 5: 在浏览器里看一眼**（没有 Phaser 的自动化测试）。在草稿目录写一个临时的模拟接口：读岛的接口返回一座带两件奇观的岛（一件 `live`、一件 `hidden`），图集接口返回一张合规的图集；让网页预览指向它。然后确认：奇观立在正确的格子上；居民走到它后面被挡住、不穿过它；切到另一座岛再回来，控制台执行 `game.textures.getTextureKeys().filter(k => k.startsWith('wonder-'))` 只有当前岛的；`hidden` 的那件显示占位块；把模拟的图集接口改成返回 404，`live` 的那件也变成占位块，控制台没有未捕获的错误。看完停掉模拟接口。
- [ ] **Step 6: 提交** — `git add -A apps/web && git commit -m "feat(web): 运行时加载图集的奇观图层"`

### Task 11: 网页：提案卡与半透明预览

**Files:**
- Modify: `apps/web/src/api.ts`、`apps/web/src/proposals.ts`、`apps/web/src/proposals.test.ts`、`apps/web/src/wonders.ts`、`apps/web/src/wonders.test.ts`、`apps/web/src/components/ProposalCard.vue`、`apps/web/src/components/IslandView.vue`、`apps/web/src/locales/proposals.ts`

**Interfaces:**
- Consumes: Task 9 的 `SceneWonder`、`WonderCell`；Task 10 的图层；Task 4 的提案体和预览。
- Produces（`api.ts`）：

```ts
export interface WonderProposalPayload { kind: 'wonder'; islandId: number; title: string; description: string; model: string; pieces: number; pieceHeight: number; content: string; cells: WonderCell[]; replaces?: number | null }
export interface WonderProposalPreview { cells: number; pieces: number; bytes: number; replacesTitle: string | null }
// Proposal 联合类型加 { kind: 'wonder'; payload: WonderProposalPayload; preview: WonderProposalPreview }
```

- Produces（`wonders.ts`）: `export function ghostWonders(pending: Proposal[], islandId: number | null): SceneWonder[]`（只取这座岛的奇观提案，`key = `wonder-ghost-${id}``，`atlas = 'data:image/png;base64,' + payload.content`，`ghost: true`，`state: 'live'`）。

要点：
- `IslandView.vue` 的 `sceneView.wonders` 变成「已建成的 + （AI 面板打开时）`ghostWonders(pending, islandId)`」。半透明预览不走 `draft`。带 `replaces` 的提案预览时，被替换的那件照常显示。
- `proposalTitle`：「奇观《{title}》」。`proposalLines`：「{pieces} 种块 · 占 {cells} 格」「免费」；`model` 不为空时加「AI 自报：{model}」；`replacesTitle` 不为空时加「替换《{replacesTitle}》」。`proposalTotal` 为 0。`proposalTitle` 和 `proposalTotal` 现在有兜底分支，TypeScript 不会提醒漏掉的种类，要主动加。
- `proposalErrorText` 加四条：`OCCUPIED`「有格子已经被占了，请让 AI 重新提交」、`WONDER_LIMIT`「这座岛已经有 5 件奇观，先拆掉一件」、`WONDERS_CLOSED`「奇观暂时没有开放」、`INVALID_WONDER`「图片不合规，请让 AI 用 validate_wonder 自查后重新提交」。英文各配一条。
- `ProposalCard.vue` 加奇观分支；`onProposalSettled` 在奇观提案确认后重新读岛。

- [ ] **Step 1: 写失败的测试**（`proposals.test.ts`、`wonders.test.ts`）
  - `wonder proposal title and lines`：有 `model` 和 `replacesTitle` 时四行，都没有时两行。
  - `proposalTotal is 0 for a wonder`。
  - `ghostWonders keeps only this island's pending wonder proposals`。
  - `proposalErrorText covers the four wonder codes`。
- [ ] **Step 2: 确认失败** — Run: `cd apps/web && npm test -- proposals wonders`，Expected: 失败。
- [ ] **Step 3: 实现。**
- [ ] **Step 4: 确认通过** — Run: `just web-check`，Expected: PASS。
- [ ] **Step 5: 提交** — `git add -A apps/web && git commit -m "feat(web): 奇观提案卡和岛上的半透明预览"`

### Task 12: 网页：信息牌、拆除、举报、岛史、访客页

**Files:**
- Create: `apps/web/src/components/WonderCard.vue`、`apps/web/src/locales/wonders.ts`
- Modify: `apps/web/src/locales/index.ts`、`apps/web/src/locales/history.ts`、`apps/web/src/events.ts`、`apps/web/src/events.test.ts`、`apps/web/src/wonders.ts`、`apps/web/src/wonders.test.ts`、`apps/web/src/components/IslandView.vue`、`apps/web/src/components/GuestView.vue`

**Interfaces:**
- Consumes: Task 9 的 `wonderAt`、`api.removeWonder`、`api.reportWonder`；Task 5 岛史里的 `title`。
- Produces: `export function wonderCardActions(w: Wonder, viewer: { isOwner: boolean; loggedIn: boolean; replaying: boolean }): ('remove' | 'report')[]`（`wonders.ts`）。

信息牌的内容（位置和样式照 `BuildingInfoSign.vue` 的 `.info-card`）：
- `live`：标题；简介（有才显示）；一行「{岛主昵称} 的岛」；`model` 不为空时一行「AI 自报：{model}」。
- `hidden`：「这件奇观已被隐藏」；岛主另见「原因：{hiddenReason}」。
- `removed`（只在回放里出现）：「这件奇观已拆除」。
- 按钮按 `wonderCardActions`：岛主、不在回放、状态是 `live` 或 `hidden` → `remove`；已登录、不是岛主、不在回放、状态是 `live` → `report`；访客和回放中没有按钮。
- 拆除要点两次：第一次点后按钮变成「确认拆除」，旁边显示原文「拆除后别人看不到。被举报过的奇观，运营 7 天内仍可查看。」
- 举报成功后按钮变成不可点的「已举报」。

`IslandView.vue` 和 `GuestView.vue` 的 `onTile`：这一格属于某件奇观时打开信息牌，优先于现有的建筑信息牌。`events.ts`：`describeEvent` 改成「建成奇观《{title}》」「拆除奇观《{title}》」（接口没给 `title` 时退回 Task 3 的无标题文案）；`replayNodes` 给 `wonder_placed` 加一个节点。

- [ ] **Step 1: 写失败的测试**
  - `wonderCardActions`：岛主 + live → `['remove']`；岛主 + hidden → `['remove']`；登录的别人 + live → `['report']`；登录的别人 + hidden → `[]`；访客 → `[]`；回放中 → `[]`。
  - `events.test.ts`：两种事件带标题和不带标题的文案；`replayNodes` 含建成节点。
- [ ] **Step 2: 确认失败** — Run: `cd apps/web && npm test -- wonders events`，Expected: 失败。
- [ ] **Step 3: 实现。**
- [ ] **Step 4: 确认通过** — Run: `just web-check`，Expected: PASS；`cd apps/web && npm test -- i18n`，Expected: 中英文键一致的检查通过。
- [ ] **Step 5: 提交** — `git add -A apps/web && git commit -m "feat(web): 奇观信息牌、拆除、举报和岛史文字"`

### Task 13: 运营后台页面

**Files:**
- Create: `apps/admin/src/views/WondersView.vue`
- Modify: `apps/admin/src/App.vue`（路由 `#/wonders`、导航「奇观」）、`apps/admin/src/api.ts`、`apps/admin/src/api.test.ts`

**Interfaces:**
- Consumes: Task 7 的三个接口。
- Produces（`api.ts`）：`api.wonders(filter: 'all' | 'reported' | 'hidden', before?: number)`；`wonderPreviewUrl(id: number): string`（`/admin/v1/wonders/${id}/preview.png`）；`ActionRequest` 加 `{ type: 'takedown' | 'restore'; wonderId: number; reason: string }`；动作标签加 `restore: '恢复作品'`。

页面：列表照 `ActionsView.vue`（表格、「加载更早的记录」、空行、401 时 `emit('expired')`），顶部三个筛选。每行显示规格 §10 列出的各项，并内嵌效果图（`<img :src="wonderPreviewUrl(id)">`，加载失败显示「图片已删除」）；已拆除的标明「已拆除」和图片的删除时间。下架和恢复照 `MemberView.vue` 的处置写法：原因必填、每次打开表单用新的 `newKey()`、原生 `confirm()`、`button.danger`、只有 `canAct` 时显示。

- [ ] **Step 1: 写失败的测试**（`api.test.ts`）：`wonders('reported', 42)` 请求 `/admin/v1/wonders?filter=reported&before=42`；`act({type:'takedown', wonderId: 7, reason: 'x'}, key)` 发出的请求体和 `Idempotency-Key` 头正确。
- [ ] **Step 2: 确认失败** — Run: `cd apps/admin && npm test`，Expected: 失败。
- [ ] **Step 3: 实现。**
- [ ] **Step 4: 确认通过** — Run: `just admin-check`，Expected: PASS。
- [ ] **Step 5: 提交** — `git add -A apps/admin && git commit -m "feat(admin): 后台的奇观页面"`

### Task 14: 全量检查与真实走一遍

**Files:**
- Modify: `README.md`（功能说明里加一段奇观，链接到规格）

- [ ] **Step 1: 全量检查** — Run: `just check`，Expected: 全部通过。Run: `just test-db`，Expected: 0 失败、0 跳过。之后 `git status` 应干净（`apps/web/src/generated` 没有未提交的变化）。
- [ ] **Step 2: 本地真实走一遍。** 新建一个一次性数据库（不要用 `town`），用 `TOWN_WONDERS=1` 启动服务和网页预览，入驻一个玩家，接上本地 MCP，然后让 AI 按 `get_wonder_guide` 造一件 5 种块以上、30 格以上的奇观。逐项确认规格 §11 表里凡是要用眼睛看的行：半透明预览、确认后建成、居民绕行、信息牌、访客页能看到、拆除、三人举报后隐藏、后台下架与恢复、回放。再用脚本通过接口放满 5 件奇观、把剩下的草地尽量占掉，确认岛页拖动和缩放不卡、居民不乱走。做完删掉这个数据库，释放用过的端口。
- [ ] **Step 3: 把走的过程里发现的问题修掉**，每个问题先写一个会失败的测试。
- [ ] **Step 4: 更新 `README.md`，提交** — `git commit -am "docs: README 加上岛上奇观"`
