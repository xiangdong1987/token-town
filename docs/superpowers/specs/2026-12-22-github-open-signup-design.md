# 用 GitHub 账号开放注册（短设计）

2026-12-22 · 已与用户确认。

## 为什么

现在入驻必须拿运营发的一次性邀请码。用户想让没有邀请码的人也能进来。邀请制原本是为了挡小号：每个新玩家都领启动金，随便注册就能开小号转钱（见 game-design.md §4 的风险表）。改成「一个 GitHub 账号对应一位玩家」，再加账号年龄和每日名额两道限制，可以保住这个初衷。

## 目标

- 服务器设置 `TOWN_OPEN_SIGNUP=1`（并已配置 GitHub 登录）时，首页出现「用 GitHub 入驻」：填昵称，到 GitHub 授权，回来就有自己的岛。
- 注册不满 `TOWN_SIGNUP_MIN_GITHUB_DAYS`（默认 30）天的 GitHub 账号不能入驻：`GITHUB_TOO_NEW`。
- 全服每个 UTC 自然日最多 `TOWN_SIGNUP_DAILY_LIMIT`（默认 20）人这样入驻：`SIGNUP_FULL`。邀请码入驻不占名额。
- 已经入驻过的 GitHub 账号走这条路就直接登录。
- 每个开放注册的玩家在 `open_signups` 里留一行（玩家、GitHub 数字 ID、时间）。

## 不做

- 不去掉邀请制，邀请码入驻照旧。
- 没有 GitHub 的注册方式。
- 后台统计页面（表里有记录，以后需要再加）。
- 不改启动金和经济规则。

## 做法

考虑过三种：

1. **GitHub 开放注册加年龄、名额限制**（选定）：复用 GitHub 入驻流程，改动最小。
2. 谁都能注册但启动金延后发：要改经济规则，小号风险最大。
3. 玩家自己发邀请：最稳，但增长慢，也不是用户要的「开放」。

## 流程

- `GET /auth/github/start?intent=signup&nickname=<昵称>`：新意图 `signup`。没开放时跳 `/?auth=SIGNUP_CLOSED`；昵称不合法时跳 `/?auth=<昵称错误码>`。
- 回调中 `signup` 的处理顺序：
  1. GitHub 已绑玩家：直接登录（与 `login` 意图相同）。
  2. 这时开关已关：`SIGNUP_CLOSED`。
  3. 读 GitHub 用户的 `created_at`，没有或格式不对就当作太新：`GITHUB_TOO_NEW`。
  4. 一个事务里：加事务级咨询锁，让名额计数串行；数当天名额，满了是 `SIGNUP_FULL`；建玩家、写绑定、写 `open_signups`、入驻建岛、签会话。任一步失败整体回滚。
  5. 成功跳到自己的岛，结果码 `github_join_ok`。
- `GET /api/v1/auth/providers` 增加 `openSignup: bool`（GitHub 已启用且开关打开）。
- 失败都跳回 `/?auth=<码>`，首页按现有方式显示提示。新增提示（中英文）：`GITHUB_TOO_NEW`、`SIGNUP_FULL`、`SIGNUP_CLOSED`。

## 留给实现者

- 从 `redeem_in` 抽出「建玩家」那一步，和 `join` 共用入驻的后半段。
- 迁移 `0024_open_signup.sql`，只加新表。
- 首页入口的样式沿用「我有邀请码」那一排。
