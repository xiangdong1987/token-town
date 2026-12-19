# GitHub 登录与找回

[开发交接](../README.md) · [技术方案](technical-design.md)

## 这是做什么的

- 已有玩家在网页「账号」面板绑定 GitHub，之后在任何浏览器点「用 GitHub 登录」就能回到自己的岛。
- 新玩家可以「用 GitHub 入驻」，仍然需要邀请码。
- 没绑定又丢了登录状态的玩家，由运营发一次性登录链接找回（见下文）。

服务器只读取 GitHub 的数字 id 和用户名，不申请任何 scope。访问令牌用完即丢，不存库。

## 注册 OAuth App

GitHub → Settings → Developer settings → OAuth Apps → New OAuth App。

| 场景 | Homepage URL | Authorization callback URL |
|---|---|---|
| 本地 `just dev`（8080） | `http://127.0.0.1:8080` | `http://127.0.0.1:8080/auth/github/callback` |
| 本地 `just web-dev`（5180） | `http://127.0.0.1:5180` | `http://127.0.0.1:5180/auth/github/callback` |

回调地址必须与 `<TOWN_PUBLIC_URL>/auth/github/callback` 完全一致。`127.0.0.1` 和 `localhost` 是两个不同的地址，cookie 也不互通，别混用。一个 OAuth App 只能登记一个回调地址，两种场景可各注册一个 App。

`client secret` 只放环境变量，不提交到仓库，也不要发给 AI。

## 环境变量

| 变量 | 默认值 | 说明 |
|---|---|---|
| `TOWN_GITHUB_CLIENT_ID` | 无 | 两个都设了才启用，空字符串算没设 |
| `TOWN_GITHUB_CLIENT_SECRET` | 无 | 同上 |
| `TOWN_PUBLIC_URL` | `http://<TOWN_ADDR>` | 回调地址由它推出 |
| `TOWN_GITHUB_OAUTH_BASE` | `https://github.com` | 只有测试或 GitHub Enterprise 才需要改 |
| `TOWN_GITHUB_API_BASE` | `https://api.github.com` | 同上 |

```bash
export TOWN_GITHUB_CLIENT_ID=...
export TOWN_GITHUB_CLIENT_SECRET=...
just dev
```

### 用 `just web-dev`（5180）开发

vite 已把 `/api` 和 `/auth` 代理到 8080，所以从 5180 发起登录、回调也走 5180 时，一切都在同一个地址下。但回调地址取自 `TOWN_PUBLIC_URL`，所以要这样启动服务端：

```bash
export TOWN_PUBLIC_URL=http://127.0.0.1:5180
just dev   # 服务端仍监听 8080
```

并在 OAuth App 里登记 `http://127.0.0.1:5180/auth/github/callback`。如果 `TOWN_PUBLIC_URL` 还是默认的 8080，回调会落到 8080 上已经构建好的网页，而不是正在开发的 5180。

## 没配置 GitHub 时

`/api/v1/auth/providers` 返回 `{"github": false}`，`/auth/github/*` 返回 404，网页没有任何 GitHub 按钮，服务器也不发任何对外请求。邀请入驻和一次性登录链接照常可用。自建服不需要做任何事。

## 运营找回登录

```bash
just login-link <玩家 id>      # 或 town-server login-link <玩家 id>
```

打印 `<TOWN_PUBLIC_URL>/login?token=…`。链接 15 分钟内有效，只能用一次；玩家不存在时退出码为 1。链接要私下发给玩家本人。

查玩家 id：

```sql
SELECT id, nickname FROM players WHERE nickname = '昵称';
```

## 绑错了怎么办

本期没有解绑功能，只能运营在数据库里手动处理。

```sql
SELECT * FROM external_identities WHERE provider = 'github' AND login = 'GitHub 用户名';
DELETE FROM external_identities WHERE provider = 'github' AND login = 'GitHub 用户名';  -- 确认后再删
```

**已知风险**：`/auth/github/start` 是 GET 请求。第三方页面可以引导一个已授权过本应用的人发起绑定或入驻：把受害者的 GitHub 绑到受害者自己的岛上，或者用攻击者手里的邀请码替受害者新建一个玩家并占用受害者的 GitHub。前提是攻击者有邀请码、受害者授权过本应用。后果只是 GitHub 被占用，按上面的 SQL 处理即可；公开前会再考虑加确认步骤。

## 结果码

网页地址里的 `auth=<结果码>`：

| 结果码 | 含义 |
|---|---|
| `github_login_ok` | 登录成功 |
| `github_not_bound` | 这个 GitHub 还没绑定任何玩家 |
| `github_bind_ok` | 绑定成功 |
| `github_join_ok` | 用 GitHub 入驻成功 |
| `GITHUB_ALREADY_BOUND` | 这个 GitHub 已绑定到别的玩家 |
| `PLAYER_ALREADY_BOUND` | 当前玩家已经绑定了另一个 GitHub |
| `AUTH_STATE_INVALID` | state 无效、过期或已用过 |
| `GITHUB_FAILED` | 与 GitHub 通信失败 |
| `UNAUTHORIZED` | 绑定时没有登录 |
| `INVITE_INVALID` | 邀请码无效 |
| `INVALID_TEXT` | 昵称不合规 |

一次性登录链接的兑换接口失败时返回 401 `LOGIN_LINK_INVALID`。

## 安全说明

- state 只能用一次，10 分钟内有效。
- 登录后的跳转只去本站固定路径。
- 对 GitHub 的请求超时 10 秒，不跟随重定向。
- 授权码、令牌、client secret 都不写进日志。
- `/login` 页面设置了 `no-referrer`，令牌也会在发请求前从地址栏抹掉。

## 本地开发库的注意事项

多个分支共用 `just db` 的数据库时，如果在迁移编号不同的分支之间切换（例如本分支有 0010/0011，并行的 workshop 分支有 0009），服务启动会报 `VersionMissing`。解决办法：给每个分支用单独的库（改 `TOWN_DATABASE_URL`），或重建本地库。`just test-db` 每次用临时库，不受影响。
