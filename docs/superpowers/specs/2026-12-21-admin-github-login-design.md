# 运营后台用 GitHub 登录（短设计）

2026-12-21 · 已与用户确认：GitHub 代替密码，验证码（TOTP）保留。

## 为什么

运营账号的密码是服务器随机生成的 64 位十六进制，只显示一次，不好保管。运营本来就有 GitHub 账号，用它代替密码更顺手；验证码继续作为第二道关，GitHub 账号被盗也进不了后台。

## 目标

- 登录页多一个「用 GitHub 登录」：GitHub 授权回来后，只填验证器 App 的 6 位验证码就进后台。
- GitHub 账号必须先在服务器上用命令行绑定到某个运营账号；没绑定的 GitHub 一律进不来。
- 绑定按 GitHub 数字 ID，对方改用户名不影响。

## 不做

- 不在网页上绑定、解绑或自助注册运营账号；只走命令行。
- 不去掉密码登录：密码 + 验证码照旧可用，作为备用。
- 玩家账号上绑的 GitHub 不会带来任何后台权限；两套身份仍完全分开。
- 不新建 GitHub OAuth 应用，也不加新的环境变量。

## 做法（选定）

考虑过三种：

1. **GitHub + 验证码，复用玩家那套 OAuth 应用与回调**（选定）：不用在 GitHub 上改配置，`/auth/github/callback` 多认一种意图 `admin`。
2. GitHub + 验证码，单独一个 OAuth 应用：后台和玩家的 GitHub 授权完全分开，但要多配一组客户端 ID/秘钥和回调地址，GitHub OAuth 应用的回调路径也限制在注册地址之下。为一个运营入口多一套配置不值得。
3. 只用 GitHub、不要验证码：最省事，但 GitHub 账号一丢后台就丢。用户选择保留验证码。

## 流程

1. 命令行 `town-server admin link-github <运营用户名> <GitHub 用户名>`：调 GitHub 公开接口 `GET /users/<用户名>` 查出数字 ID，存进 `admin_users.github_id`（唯一）和 `github_login`（只用于展示）。`admin unlink-github <运营用户名>` 解绑。`admin reset` 不动绑定，`admin disable` 后 GitHub 也登不进。
2. 登录页按钮跳 `/auth/github/start?intent=admin`，沿用现有的 state cookie、一次性 state、10 分钟有效。
3. 回调里 `admin` 意图：按 GitHub ID 找未停用的运营账号。
   - 找不到 → 跳 `/admin/?auth=ADMIN_GITHUB_NOT_LINKED`，不签发任何东西。
   - 找到 → 新建一张 5 分钟、只能用一次的登录票（库里只存摘要），下发 `town_admin_ticket` cookie（Path=/admin、HttpOnly、Secure、SameSite=Strict），跳 `/admin/?auth=github_totp`。
   - state 不对、GitHub 出错 → 跳 `/admin/?auth=<结果码>`（与玩家流程同样的结果码）。
4. 网页看到 `auth=github_totp` 只显示验证码框，提交 `POST /admin/v1/login/github {code}`。服务器校验票据和验证码：
   - 失败次数与密码登录共用（连续 5 次锁 15 分钟），同一验证码不能用两次。
   - 成功后票据作废、签发与密码登录完全相同的 12 小时会话，删除票据 cookie。
   - 票据缺失、过期或已用 → 401 `ADMIN_GITHUB_TICKET_INVALID`，提示重新点 GitHub 登录。
5. `GET /admin/v1/login/methods` → `{"github": true|false}`，登录页据此决定是否显示按钮（没配 GitHub 时不显示）。

## 留给实现者

- 密码登录与 GitHub 登录共用「校验验证码、记失败、签会话」那一段，抽成一个函数。
- 迁移只加可空列和新表，兼容 start-first 滚动更新。
- 结果码在登录页的中文提示。
