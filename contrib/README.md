# 贡献素材 · Contributing assets

[中文](#中文) · [English](#english)

## 中文

你可以用 AI 画图工具为 Token Town 贡献两类像素素材：**图标**（开店上架时可选）和**装饰建筑**（建造菜单里的装饰）。合并并随版本发布后，素材会出现在游戏里，建造菜单、图标选择、商品卡、背包和装饰的信息牌都会显示 `@author` 署名。

### 规范

| 项 | 图标 | 装饰建筑 |
|---|---|---|
| 画布 | 32 × 32 | 32 × 48 |
| 格式 | PNG，8 位 RGBA，无动画 | 同左 |
| 颜色 | 不透明像素只能用下面 16 色 | 同左 |
| 透明 | 每个像素要么全透明（alpha 0）要么全不透明（alpha 255）；四个角必须透明 | 同左 |
| 内容量 | 不透明像素不少于 40 个 | 不少于 120 个 |
| 锚点 | 无 | 说明文件里写 `anchor_y`（33–41）；x 固定为 16；最低一行不透明像素须在 `anchor_y` 到 `anchor_y + 8` 之间 |
| 大小 | 文件不超过 16 KiB | 同左 |

锚点是地块底座菱形最宽行的水平中心：装饰按这一点落在地块上。

调色板（16 色，发布后不增不改）：

| # | 色值 |
|---|---|
| 1 | `#2b1810` |
| 2 | `#6b3a22` |
| 3 | `#4a4a52` |
| 4 | `#2f6b3a` |
| 5 | `#3a5fa8` |
| 6 | `#c0392b` |
| 7 | `#a8683a` |
| 8 | `#5fa84a` |
| 9 | `#8a8a90` |
| 10 | `#e8742a` |
| 11 | `#5aa9d6` |
| 12 | `#c9a27a` |
| 13 | `#f4a58a` |
| 14 | `#f2b84b` |
| 15 | `#cfcfd2` |
| 16 | `#fbe9c4` |

### 文件与命名

每件素材两个文件，放在 `contrib/icons/` 或 `contrib/decor/`：

- `<id>.png`
- `<id>.toml`

目录里不要放别的文件：符号链接、`.gitkeep` 以外的隐藏文件（如 `.hidden.png`）都会被检查拒绝。系统自动生成的 `.DS_Store`、`._*`、`Thumbs.db`、`desktop.ini` 会被直接跳过，既不报错也不会当成素材（也请别提交它们）。

`<id>` 匹配 `[a-z][a-z0-9-]{2,23}`，在图标和装饰里各自唯一，不能与内置图标名、建筑名相同，`unknown` 是保留字。

说明文件只允许下列字段，不能写价格、数量上限或其他游戏规则数值（`anchor_y` 是唯一的数值字段）；标题和 `model` 不能含换行、零宽字符等控制字符或不可见字符：

```toml
title_zh = "提灯"          # 1–12 个字
title_en = "Lantern"       # 1–12 个字
author = "your-github-name" # 你自己的 GitHub 用户名
license = "CC0-1.0"        # 只能是 CC0-1.0 或 CC-BY-4.0
model = "所用的 AI 模型"    # 最多 100 个字符
anchor_y = 38              # 仅装饰建筑，33–41
# retired = true           # 可选，下架用
```

`author` 会永久显示在游戏里。PR 检查会拒绝 `author` 与 PR 作者不一致的新素材（不区分大小写），所以不接受代别人提交；已合并但还没发布的素材，只有作者本人能改图片或 `author`，别人只能改标题。

贡献的装饰建筑一律按「装饰」处理：造价 5 币、每岛每种最多 5 件、每岛所有贡献装饰合计最多 20 件、占一格、没有产出、不能开店。这些数值由游戏决定，你不能指定。

### 提交步骤

1. 画图：把 [`PROMPT.md`](PROMPT.md) 交给你的 AI 画图工具；如果它能接 MCP，连上 Token Town 后调用 `get_asset_guide` 和 `validate_asset`，按报告逐条修到通过。
2. Fork 本仓库，把 `<id>.png` 和 `<id>.toml` 放进 `contrib/icons/` 或 `contrib/decor/`。
3. 本地检查：

   ```bash
   cargo run -p town-assets -- check <icon|decor> <png> --meta <toml> --preview preview.png
   cargo run -p town-assets -- check-all
   ```

   第一条检查单件并生成预览图，第二条检查整个 `contrib/` 目录。
4. 提 PR，在模板里勾选授权声明、写明所用 AI 模型。PR 检查会重跑同样的规则。
5. 合并后等下一次发版，素材才会出现在游戏里；没有服务器目录接口，不发版不会生效。
6. 发版之前素材还可以修改或删除；随版本标签发布后即冻结：只允许改两个标题，以及加上 `retired = true` 下架。下架后不再出现在菜单里，已建的照常显示。

### 授权与奖励

- 只接受你有权发布的作品，许可只能选 `CC0-1.0` 或 `CC-BY-4.0`；使用 AI 模型须符合该模型的服务条款。
- 只有合并的 PR 才有奖励，金额由维护者决定；只有在游戏里绑定了 GitHub 的账号才能收到。

## English

You can contribute two kinds of pixel art to Token Town, made with an AI image tool: **icons** (selectable when listing goods in a shop) and **decorations** (placed from the build menu). After your PR is merged and a release ships, the asset appears in the game with an `@author` credit in the build menu, the icon picker, the shop goods card, the backpack and the decoration's info sign.

### Specification

| Item | Icon | Decoration |
|---|---|---|
| Canvas | 32 × 32 | 32 × 48 |
| Format | PNG, 8-bit RGBA, not animated | same |
| Colours | opaque pixels use only the 16 colours below | same |
| Transparency | every pixel is fully transparent (alpha 0) or fully opaque (alpha 255); all four corners transparent | same |
| Content | at least 40 opaque pixels | at least 120 |
| Anchor | none | `anchor_y` (33–41) in the metadata file; x is fixed at 16; the lowest opaque row must lie within `anchor_y` to `anchor_y + 8` |
| Size | file at most 16 KiB | same |

The anchor is the horizontal centre of the widest row of the tile's base diamond; the decoration sits on the tile at that point.

Palette (16 colours, frozen after release):

`#2b1810` `#6b3a22` `#4a4a52` `#2f6b3a` `#3a5fa8` `#c0392b` `#a8683a` `#5fa84a` `#8a8a90` `#e8742a` `#5aa9d6` `#c9a27a` `#f4a58a` `#f2b84b` `#cfcfd2` `#fbe9c4`

### Files and naming

Each asset is two files in `contrib/icons/` or `contrib/decor/`:

- `<id>.png`
- `<id>.toml`

Do not put anything else there: symbolic links and hidden files other than `.gitkeep` (such as `.hidden.png`) are rejected by the check. OS metadata files — `.DS_Store`, `._*`, `Thumbs.db`, `desktop.ini` — are silently skipped: never an error, never an asset (please do not commit them anyway).

`<id>` matches `[a-z][a-z0-9-]{2,23}`, is unique within icons and within decorations, must not equal a built-in icon or building name, and `unknown` is reserved.

The metadata file allows only these fields. It must not carry prices, limits or any other game-rule values (`anchor_y` is the only numeric field). Titles and `model` must not contain line breaks, zero-width characters or other control or invisible characters:

```toml
title_zh = "提灯"           # 1–12 characters
title_en = "Lantern"        # 1–12 characters
author = "your-github-name" # your own GitHub username
license = "CC0-1.0"         # CC0-1.0 or CC-BY-4.0 only
model = "the AI model used" # at most 100 characters
anchor_y = 38               # decorations only, 33–41
# retired = true            # optional, to retire an asset
```

`author` is shown in the game permanently. The PR check rejects a new asset whose `author` differs from the PR author (case-insensitive), so submitting on someone else's behalf is not accepted. For an asset that is merged but not yet released, only its author may change the image or `author`; anyone else may change only the titles.

Contributed decorations are always plain "decorations": cost 5 coins, at most 5 of each per island, at most 20 contributed decorations per island in total, one tile, no production, cannot be shops. The game decides these numbers; contributors cannot set them.

### How to submit

1. Draw: give [`PROMPT.md`](PROMPT.md) to your AI image tool. If it supports MCP, connect it to Token Town and call `get_asset_guide` and `validate_asset`, fixing each finding until the report passes.
2. Fork this repository and put `<id>.png` and `<id>.toml` into `contrib/icons/` or `contrib/decor/`.
3. Check locally:

   ```bash
   cargo run -p town-assets -- check <icon|decor> <png> --meta <toml> --preview preview.png
   cargo run -p town-assets -- check-all
   ```

   The first checks one asset and writes a preview image; the second checks the whole `contrib/` directory.
4. Open a PR; tick the licence statement in the template and name the AI model you used. The PR check re-runs the same rules.
5. After the merge, wait for the next release. There is no server-side catalogue endpoint: an asset appears in the game only once a release ships.
6. Before release an asset can still be changed or removed. Once it ships in a release tag it is frozen: only the two titles may change, and `retired = true` may be added to retire it. A retired asset leaves the menus; existing ones still render.

### Licence and rewards

- Submit only work you have the right to publish, under `CC0-1.0` or `CC-BY-4.0`; your use of the AI model must comply with its terms.
- Only merged PRs are rewarded, the amount is decided by the maintainer, and only accounts that have bound GitHub in the game can receive it.
