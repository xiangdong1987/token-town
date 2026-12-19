# 共建运营手册

[开发交接](../README.md) · [贡献素材](../contrib/README.md) · [部署](deploy.md)

给维护者看：玩家用 AI 画图工具贡献素材，从 PR 到上线再到发奖励，各步骤怎么操作。玩家侧的规范和提交步骤在 [contrib/README.md](../contrib/README.md)。

## 整体流程

1. 玩家提 PR，往 `contrib/icons/` 或 `contrib/decor/` 放一对 `<id>.png` 与 `<id>.toml`。
2. 工作流 `contrib` 自动检查并生成预览图，维护者看预览、审核授权声明，合并。
3. 下次发版（打 `vX.Y.Z` 标签）后，素材随新版本上线。**没有服务器目录接口**：网页构建时读取 `contrib/`，服务端把它编进程序，不发版不生效。
4. 维护者用 `town-server award` 给合并 PR 的作者发游戏币。

## PR 自动检查

工作流 `.github/workflows/contrib.yml` 在 PR 改动 `contrib/**`、`crates/town-assets/**` 或工作流本身时运行：

- 触发器是 `pull_request`（不是 `pull_request_target`），权限只有 `contents: read`，不使用任何 secret，所以 fork 来的 PR 也在无凭据环境里跑。
- 对整个 `contrib/` 执行 `town-assets check-all`，规则包括：画布与调色板、透明度、像素数量、锚点、文件大小、id 与说明文件字段、重名与冲突、`pr_author`、`frozen`。
- `pr_author`：相对 PR 目标分支（`--pr-base`）新增的素材，`author` 必须等于 PR 作者（不区分大小写）。
- `frozen`：相对最近的发布标签（`--base`）已发布的素材不能改动，只允许改两个标题和加 `retired = true`。仓库还没有 `v` 开头的版本标签时这一条不生效。
- 再跑 `cargo test -p town-core --locked contrib_ids_do_not_collide_with_builtins`，确认贡献 id 不和内置图标、建筑重名。
- 检查结果写进工作流的运行摘要；预览图作为名为 `previews` 的工作流产物上传（失败时也上传），在运行页面下载。**检查不会在 PR 里评论。**

本地可以跑同样的检查：`just assets-check`（等价于 `cargo run -p town-assets --locked -- check-all`，不含 `frozen` 与 `pr_author`，这两条需要 `--base`、`--pr-base`、`--pr-author`，见 `town-assets` 的用法说明）。`just check` 已包含它。

## 发奖命令

素材合并后，给作者发奖励（金额由你决定，1 到 100 000 的整数游戏币）：

```bash
town-server award <PR 编号> <金额> --admin <运营用户名> [--reason <说明>]
```

线上用容器执行，和其它运营命令一样（见 [部署](deploy.md)）：

```bash
sudo docker exec $C town-server award 42 50 --admin ops --reason "第一件贡献素材"
```

- `--admin` 必须是未停用的 `operator` 运营账号；`--reason` 可省略，默认写「合并贡献 PR #编号」，最长 500 字。
- 命令向 GitHub 读取这个 PR 的公开信息（作者、是否合并）。仓库由环境变量 `TOWN_CONTRIB_REPO` 指定，默认 `xiangdong1987/token-town`；可选 `TOWN_GITHUB_TOKEN` 提高 GitHub 的访问限额（只放进请求头，不打印）；API 地址用 `TOWN_GITHUB_API_BASE`（默认 `https://api.github.com`）。**不需要配置 GitHub 登录。**
- 按 PR 作者不可变的 GitHub 数字编号找到绑定的玩家，不按会变的用户名。
- 一个事务里写一条 `award` 处置记录、一行 `pr_award` 账本、增加余额、写发奖记录。同一仓库同一 PR 只发一次，并发两次也只有一次成功。
- 奖励可在运营后台的处置记录列表里看到。玩家网页没有账本视图，不会在那里看到「贡献奖励」。

退出码：0 成功，2 参数错误，1 其它失败。常见报错：

| 报错 | 含义与处理 |
|---|---|
| 找不到这个 PR：检查编号和 TOWN_CONTRIB_REPO | 编号不对，或仓库配置不对 |
| 这个 PR 还没有合并，不能发奖 | 先合并再发 |
| PR 作者 X 尚未绑定游戏账号：请对方先在游戏里绑定 GitHub | 作者要先在游戏里绑定 GitHub，之后重跑同一条命令 |
| PR 作者绑定的玩家尚未入驻本世界 | 对方账号还不是本世界成员 |
| 这个 PR 已经发过奖（处置记录 #N），不重复发放 | 已发过，去后台看那条记录 |
| 金额须为 1 到 100000 的整数，且发放后余额不超过上限 | 调整金额 |
| 找不到这个运营账号，或它已停用、不是 operator | 检查 `--admin` |
| 仓库须写成 owner/name…／说明最多 500 字 | 检查 `TOWN_CONTRIB_REPO` 或 `--reason` |
| 读取 GitHub 失败：HTTP 401 / 403 / 429 / 5xx / 连接失败 | 令牌无效、被限流或 GitHub 暂时不可用；设置 `TOWN_GITHUB_TOKEN` 或稍后重试 |
| 读取 GitHub 失败：意外的回复（重定向） | 仓库改名或迁移了，改 `TOWN_CONTRIB_REPO` |
| 读取 GitHub 失败：PR 没有作者信息 | 作者账号已删除，无法确定发给谁 |

### 发错了怎么办

发奖记录和账本都只追加，**不能删除**。发错金额或发错人时，在运营后台提交一张**调整单**扣回（或补发），原发奖记录保留，同一 PR 也不能再用 `award` 重发。

## 仓库守护：CODEOWNERS 与分支保护

`.github/CODEOWNERS` 把规则与守护路径归维护者：`town-core`、`town-server`、`town-assets`、`.github/`、`contrib/palette.hex`、`contrib/README.md`、`contrib/PROMPT.md`。

**CODEOWNERS 本身不拦合并。** 只有在 `main` 的分支保护里开启「Require review from Code Owners」之后，改动这些路径的 PR 才必须有代码所有者批准。步骤：

1. 打开仓库 Settings → Branches。
2. 在 Branch protection rules 里为 `main` 新建规则（已有就编辑）。
3. 勾选「Require a pull request before merging」。
4. 勾选其下的「Require review from Code Owners」。
5. 保存规则。

不要把 `contrib / check` 设为必需状态检查：工作流按路径触发，没改 `contrib/` 的 PR 不会运行它，必需检查会一直显示等待中而无法合并。

**取舍：** 开启后，维护者自己的 PR 也需要代码所有者批准——而你是唯一的所有者，GitHub 不允许自己批准自己的 PR。可选做法：

- 允许管理员绕过（取消勾选「Do not allow bypassing the above settings」，或把你加进绕过名单）：自己的 PR 可以直接合并，代价是守护对你自己不生效；
- 不允许绕过：最严格，但单人维护时需要第二个有权限的审核人。

## 发版与素材冻结

- 素材从发版算起冻结：还没随版本标签发布的素材，可以随时改、改名、删除。
- 随 `vX.Y.Z` 标签发布后，该素材的 `id`、PNG、`anchor_y`、`author`、`license`、`model` 不能再改；只允许改两个标题，或加 `retired = true` 下架。
- 下架后素材不再出现在建造菜单和图标选择里，已经建好的照常显示，旧岛史照常回放。
- PR 检查拿最近的 `v` 开头标签比较（`frozen` 规则）。
- 调色板（`contrib/palette.hex`）发布后不增不改。

## 已知限制

1. **滚动更新窗口。** 线上先起新版再停旧版。窗口内，旧实例对包含它不认识的贡献素材 id 的事件做历史快照回放（`?atSeq=n`）会返回 500；当前岛屿、历史列表、背包和交易不受影响。第一个引入贡献素材的版本还有一点：已经有玩家建了这类素材的岛，在旧实例上会不可用，直到旧实例被替换。
2. **PR 检查不在 PR 里评论。** 预览图是工作流产物，要到运行页面下载。
3. **发错的奖励不能删除**，只能用调整单抵消。
4. **真实 GitHub 往返和真实 AI 出图由维护者验收**，没有自动化测试覆盖；自动化测试用本地假 GitHub 服务和固定的 fixture 图片。
