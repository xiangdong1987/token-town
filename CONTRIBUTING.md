# 贡献指南

> 代码采用 [MIT 许可证](LICENSE)。提交代码即表示你同意以 MIT 许可证发布你的贡献；新增素材的许可单独登记，见下文。

## 开发流程

1. 先读 [README.md](README.md) 与 `docs/` 下三份方案，确认改动属于当前阶段。
2. 先写能复现问题或描述新规则的失败测试，再实现。
3. 提交前在本地跑通 `just check`（格式、clippy、Rust 测试、网页测试与构建）。涉及数据库时再先 `just db`，然后跑 `just test-db`。需要先安装 [just](https://github.com/casey/just)。

## 代码约定

- 游戏规则只写在 `crates/town-core`。它不能依赖数据库、网络、MCP 或任何平台 SDK；时间、种子、规则版本由调用方显式传入。
- 金额一律用整数游戏币，不用浮点数；结果不能依赖哈希表遍历顺序或本机时区。
- `town-server` 是唯一写入方。网页、桌面端、MCP 不重复实现结算。
- 公共构建不得要求 Steam 账号、Steamworks SDK 或模型密钥。

## 贡献素材

想用 AI 画图工具为游戏贡献图标或装饰建筑，见 [contrib/README.md](contrib/README.md)：规范、调色板、提交步骤、授权与奖励都在那里，给 AI 的提示词在 [contrib/PROMPT.md](contrib/PROMPT.md)。提 PR 后会自动运行检查，本地可先跑 `just assets-check`。维护者的发奖、分支保护等操作见 [docs/co-creation-ops.md](docs/co-creation-ops.md)。

## 依赖与素材

- 新增依赖前确认其许可允许再分发，并在 PR 说明里写明。
- 新增美术或声音素材必须登记到 [assets/ASSETS.md](assets/ASSETS.md)，写明作者、来源和许可。素材许可不默认沿用代码许可。
- 不提交玩家数据、真实运营数据、密钥或签名材料。
