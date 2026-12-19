# 部署到自己的服务器

[开发交接](../README.md) · [GitHub 登录](github-login.md)

数据库和服务分开部署，放在同一台 Linux 服务器上，各自起停、升级。服务有两种部署方式：

| | A. 命令行（普通 Docker） | B. Swarm + Portainer（town.xfuteam.com 用这种） |
|---|---|---|
| 数据库 | 命令行栈 `token-town-postgres` | 同左 |
| 服务 | 命令行栈 `token-town`，服务器上构建镜像 | Portainer 的 Swarm 栈 `token-town`，用 GHCR 镜像 |
| 升级 | `git pull` 后重建，停几十秒 | 手动触发，滚动更新不停服，失败自动回滚 |
| 适合 | 自建服、想简单 | 已有 Portainer、要求不停服 |

服务器从不调用 AI 模型，也不需要任何模型密钥。

## 准备

- 一台 Linux 服务器（x86_64 或 arm64）。方式 A 在服务器上编译 Rust，建议 2 GB 内存以上。
- Docker Engine 24 以上，带 `docker compose` 插件。
- 一个域名，A（或 AAAA）记录指向服务器公网 IP。
- 防火墙放行 TCP 80、443。数据库和服务端口都只在本机，不对外。

### 为什么必须 HTTPS 和固定域名

- 登录状态放在 cookie 里，走公网必须加密，否则会话令牌可被截获。
- GitHub 登录的回调地址是 `<TOWN_PUBLIC_URL>/auth/github/callback`，必须与 OAuth App 里登记的完全一致。
- `TOWN_PUBLIC_URL` 是玩家在浏览器里看到的站点地址，邀请链接和一次性登录链接也用它拼出。末尾不要带 `/`。

## 一、数据库栈

两种方式相同，只需做一次。先建与服务共享的网络：

```bash
docker network create town-net                                   # 方式 A
docker network create -d overlay --attachable town-swarm         # 方式 B（要先做「二B」的第 1 步开启 Swarm）
```

```bash
git clone https://github.com/xiangdong1987/token-town.git
cd token-town
cp deploy/postgres/env.example deploy/postgres/.env
chmod 600 deploy/postgres/.env
openssl rand -hex 24          # 生成密码，填进 deploy/postgres/.env 的 POSTGRES_PASSWORD
# 方式 B 还要在 deploy/postgres/.env 里加一行 TOWN_DB_NETWORK=town-swarm

docker compose -f deploy/postgres/compose.yaml up -d
docker compose -f deploy/postgres/compose.yaml ps     # 等到显示 (healthy)
```

说明：

- 容器名 `town-db`，数据卷 `town-db-data`。卷名固定，删栈（`down`）不会删数据。
- 默认不映射宿主端口，只有同一网络里的容器能连。需要在宿主机上用图形工具连库时，取消 `deploy/postgres/compose.yaml` 里 `ports` 两行的注释（只监听 `127.0.0.1:55432`），用完改回。
- `POSTGRES_PASSWORD` 只在数据卷第一次初始化时生效，之后改 `.env` 没用，见「常见问题」。
- 数据库升级小版本：`docker compose -f deploy/postgres/compose.yaml pull && docker compose -f deploy/postgres/compose.yaml up -d`。跨大版本（17→18）要先 `pg_dump` 再导入，不能直接换镜像。

服务连数据库用 `TOWN_DATABASE_URL=postgres://town:<密码>@town-db:5432/town`，密码与 `deploy/postgres/.env` 一致。

## 二A、服务：命令行栈

```bash
cp deploy/env.example deploy/.env
chmod 600 deploy/.env
```

编辑 `deploy/.env`：

| 变量 | 说明 |
|---|---|
| `TOWN_DOMAIN` | 站点域名，如 `town.example.com` |
| `TOWN_DATABASE_URL` | 见上 |
| `TOWN_GITHUB_CLIENT_ID` / `TOWN_GITHUB_CLIENT_SECRET` | 可选，见「GitHub 登录」 |
| `TOWN_ADMIN_DIR` | 可选，设为 `/app/admin` 启用运营后台页面，见「运营后台」 |

```bash
docker compose -f deploy/compose.yaml up -d --build
docker compose -f deploy/compose.yaml ps        # server 显示 healthy
```

server 只监听 `127.0.0.1:8092`，对外 HTTPS 见「三」。运营命令：`docker compose -f deploy/compose.yaml exec server town-server invite 3`。

升级：

```bash
deploy/backup.sh
git pull
docker compose -f deploy/compose.yaml up -d --build
docker image prune -f
```

升级期间会停几十秒。服务器内存小时可以在本机构建后传过去：`docker build --platform linux/amd64 -t token-town:latest . && docker save token-town:latest | gzip | ssh <服务器> 'gunzip | docker load'`，再在服务器上不带 `--build` 执行 `up -d`。

## 二B、服务：Swarm + Portainer，触发式滚动更新

### 结构

```
浏览器 ─HTTPS─> nginx(宿主机) ─> 127.0.0.1:8092 ─> token-town-edge ─town-swarm─> token-town_server ─town-swarm─> town-db
                                                   （普通容器）                     （Swarm 服务）
```

- **`token-town_server`**：Swarm 服务，1 个副本，不发布任何端口。Swarm 发布的端口会无视 `127.0.0.1` 暴露到公网，所以不用它。
- **`token-town-edge`**：很小的 nginx 普通容器（`deploy/edge`），只在 `127.0.0.1:8092` 监听，转发到 overlay 网络上的别名 `town-server`。服务更新时它不用重启。
- **更新**：先起新容器，健康检查通过后才停旧容器（`start-first`）；新容器 30 秒内不健康或退出就自动回滚到旧版本。
- 实时推送在进程内广播。更新那几秒新旧容器同时接请求，个别玩家可能漏掉这几秒的实时刷新，刷新页面即可。平时只有一个副本。

### 1. 开启 Swarm（整台机器一次）

```bash
sudo docker swarm init --advertise-addr 127.0.0.1 --listen-addr 127.0.0.1:2377 --data-path-addr 127.0.0.1
```

只绑本机：单机 Swarm 不需要别的节点。开启后：

- 已有的普通容器和 Compose 栈照常运行，Portainer 里也照常能看、改、重新部署（已实测 Portainer CE 2.45 LTS）。
- **Portainer 网页里新建的栈都会变成 Swarm 栈**（页面会提示「deployed using the equivalent of docker stack deploy」），不能再在网页上新建普通 Compose 栈。以后其他项目要么用 Swarm 栈，要么在命令行建普通栈。
- Swarm 的 VXLAN 端口（UDP 4789）仍会监听所有网卡，装上防火墙单元在公网网卡上丢掉它（网卡名用 `ip -o -4 addr show scope global` 查）：

```bash
sudo cp deploy/swarm/vxlan-firewall.service /etc/systemd/system/token-town-swarm-firewall.service
sudo sed -i 's/@IFACE@/ens3/g' /etc/systemd/system/token-town-swarm-firewall.service
sudo systemctl daemon-reload && sudo systemctl enable --now token-town-swarm-firewall
```

然后按「一」建 `town-swarm` 网络和数据库栈。

### 2. 镜像

`.github/workflows/docker.yml`：

| 时机 | 推送的标签 | 线上 |
|---|---|---|
| 合并到 `main` | `sha-<提交前 7 位>`、`main` | 不变 |
| 发布 GitHub Release（如 `v0.1.0`） | `v0.1.0`、`sha-<提交前 7 位>`、`latest` | 滚动更新到这个版本 |
| 发布勾选了 pre-release 的 Release | `v0.1.0-rc.1`、`sha-<提交前 7 位>` | 不变 |
| 手动 Run workflow（回滚） | `sha-<提交前 7 位>`、`latest` | 滚动更新到所填版本 |

Swarm 栈用 `latest`，所以只有发 Release（或手动回滚）才会改变线上版本。第一次推送后，到 GitHub 的 Packages → token-town → Package settings 把可见性改成 Public（仓库本身公开）；或者在 Portainer → Registries 里配好 GHCR 账号。

### 3. Portainer 建栈

Stacks → Add stack，名字 **`token-town`**，选 Repository：

- Repository URL：`https://github.com/xiangdong1987/token-town`
- Repository reference：`refs/heads/main`
- Compose path：`deploy/swarm/stack.yml`
- GitOps updates：打开 **Webhook**，打开 **Re-pull image**。不要开定时轮询，否则就不是触发式了。
- Environment variables：

  | 变量 | 值 |
  |---|---|
  | `TOWN_DATABASE_URL` | `postgres://town:<密码>@town-db:5432/town` |
  | `TOWN_PUBLIC_URL` | `https://<你的域名>` |
  | `TOWN_GITHUB_CLIENT_ID` / `TOWN_GITHUB_CLIENT_SECRET` | 可选 |
  | `TOWN_ADMIN_DIR` | 可选，`/app/admin` 启用运营后台页面 |

### 4. 入口容器

```bash
docker compose -f deploy/edge/compose.yaml up -d
curl -fsS http://127.0.0.1:8092/api/v1/health
```

端口不是 8092 时，复制 `deploy/edge/env.example` 为 `deploy/edge/.env` 改 `TOWN_HOST_PORT`，nginx 站点同步改。

### 5. 自动发布

GitHub 仓库 Settings → Secrets and variables → Actions：secret `PORTAINER_WEBHOOK_URL` 填 Portainer 栈的 webhook 地址，变量 `SITE_URL` 填 `https://<你的域名>`。

### 发版与回滚

升级一律通过 GitHub Release：

1. 确认要发布的内容已经合并到 `main`，CI 通过。
2. GitHub → Releases → Draft a new release → Choose a tag 填新版本号（如 `v0.2.0`，基于 `main` 创建）→ 写更新说明 → Publish release。
   也可以用命令行：`gh release create v0.2.0 --target main --generate-notes`。
3. 工作流自动：构建这个版本，推送 `v0.2.0` 和 `latest`，调 Portainer webhook 让 Swarm 滚动更新，再轮询 `<SITE_URL>/api/v1/health`，等 `version` 变成这个版本的提交号（最多 5 分钟）。
4. 新容器不健康时 Swarm 自动回滚，线上仍是旧版本，工作流会失败并提示去 Portainer 看 `token-town_server` 的任务和日志。

版本号用 `v主.次.修订`：只修 bug 加修订号，加功能加次版本号。想先构建镜像、不上线，就勾选 pre-release（如 `v0.2.0-rc.1`）。

**回滚**：Actions → image → Run workflow，`ref` 填之前的版本号（如 `v0.1.0`），同样是滚动更新。不经过 GitHub 时，也可以在 Portainer 里对栈点 Pull and redeploy（拉取当前的 `latest`）。

**数据库迁移**：新容器启动时执行迁移，此时旧容器还在服务，所以迁移必须兼容旧代码（只加表、加可空列、加索引；删列或改名分两次发布）。做不到兼容的迁移会有短暂错误，发布前在 PR 里说明。

### 健康检查

- 镜像和栈文件都带健康检查（`/api/v1/health`），Swarm 据此决定何时切流量、何时回滚，Portainer 里显示 healthy / unhealthy。
- `/api/v1/health` 返回 `{"status":"ok","rulesVersion":1,"version":"<提交号>"}`。
- 服务端收到停止信号后不再接受新连接，处理完进行中的请求再退出（最多 15 秒）。

### 运营命令

Swarm 的容器名带随机后缀，先查出来再执行：

```bash
C=$(sudo docker ps -q -f name=token-town_server | head -1)
sudo docker exec $C town-server invite 3
sudo docker exec $C town-server login-link 12
sudo docker exec $C town-server moderate hide 34
```

## 三、对外 HTTPS

### 用宿主机 nginx（推荐）

模板在 `deploy/nginx/town.example.com`，反代到 `127.0.0.1:8092`（方式 A 的 server 或方式 B 的入口容器），已处理好实时刷新用的 SSE 长连接。把文件名和 `server_name` 换成你的域名：

```bash
D=town.example.com
sed "s/town.example.com/$D/g" deploy/nginx/town.example.com | sudo tee /etc/nginx/sites-available/$D >/dev/null
sudo ln -s ../sites-available/$D /etc/nginx/sites-enabled/
sudo nginx -t && sudo systemctl reload nginx
sudo certbot --nginx -d $D --redirect
```

certbot 会补上 443 和 HTTP→HTTPS 跳转，并由 `certbot.timer` 自动续期。

### 用自带的 Caddy（仅方式 A，宿主机 80/443 空闲时）

在 `deploy/.env` 里加 `COMPOSE_PROFILES=caddy` 和 `TOWN_DOMAIN`，再 `docker compose -f deploy/compose.yaml up -d`。Caddy 自动申请并续期证书。

## GitHub 登录（可选）

1. GitHub → Settings → Developer settings → OAuth Apps → New OAuth App。
2. Homepage URL 填 `https://<你的域名>`，Authorization callback URL 填 `https://<你的域名>/auth/github/callback`。
3. 方式 A：把 Client ID 和 secret 填进 `deploy/.env`，再 `up -d`。方式 B：填进 Portainer 栈的环境变量，Update the stack。

细节与运营处理见 [github-login.md](github-login.md)。

## 运营

邀请和登录链接要私下发给本人。查玩家 id、直接看数据库：

```bash
docker exec -it town-db psql -U town -d town
```

```sql
SELECT id, nickname FROM players ORDER BY id;
```

## 运营后台

经济管理后台给运营看全服币量与流水、冻结账号、开调整单。玩家看不到，AI 也调用不到：

- 接口在 `/admin/v1`，只认运营账号的会话 Cookie（`town_admin`，Path=/admin、HttpOnly、Secure、SameSite=Strict）。玩家会话、AI 令牌访问任何后台接口都返回 401，`town-mcp` 里没有后台工具。
- 运营账号单独存表（`admin_users`），登录要密码加 6 位 TOTP 验证码。连续输错 5 次锁 15 分钟，同一个验证码只能用一次。
- 两种角色：`viewer` 只读（看板、查玩家、查流水、看处置记录），`operator` 另外能冻结、解冻、开调整单。
- 每次处置写一条 `admin_actions` 记录（操作人、时间、原因），这张表和 `ledger` 都只能追加，数据库触发器拒绝修改和删除。调整单写一行新的 `admin_adjust` 账本，不改旧行，扣回后余额不能为负。
- 冻结后该玩家不能建造、上架、补货、购买、领每日委托，别人也买不了 TA 的店；浏览、留言、手记不受影响。

### 1. 打开后台页面

镜像里已经带了后台前端（`/app/admin`），但默认不挂载。要启用：

- 方式 A：在 `deploy/.env` 里加 `TOWN_ADMIN_DIR=/app/admin`，再 `docker compose -f deploy/compose.yaml up -d`。
- 方式 B：在 Portainer 栈的环境变量里加 `TOWN_ADMIN_DIR` = `/app/admin`，Update the stack。

之后打开 `https://<你的域名>/admin/`。不设这个变量时 `/admin/` 返回 404；`/admin/v1` 接口始终存在，但没有运营账号谁也登录不了。社区自建服可以不启用。

想再加一道门槛，可以在宿主机 nginx 里只允许办公网 IP 访问 `/admin/`（放在 `location /` 之前）：

```nginx
location /admin/ {
    allow 203.0.113.0/24;   # 换成你的出口 IP
    deny all;
    proxy_pass http://127.0.0.1:8092;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

### 2. 创建第一个运营账号

账号只能在服务器上用命令行建，没有注册页面。密码由服务器随机生成，库里只存摘要：

```bash
# 方式 A
docker compose -f deploy/compose.yaml exec server town-server admin create ops operator
# 方式 B
C=$(sudo docker ps -q -f name=token-town_server | head -1)
sudo docker exec $C town-server admin create ops operator
```

用户名用 2–32 位小写字母、数字和 `_ . -`。角色省略时是 `viewer`（只读）。输出三行：

```
密码：<64 位十六进制>
TOTP 密钥：<Base32>
验证器链接：otpauth://totp/...
```

这些只显示一次：

1. 把密码存进密码管理器。
2. 用手机验证器 App（Google Authenticator、1Password、Authy 等）添加账号：手动输入 TOTP 密钥，或把验证器链接转成二维码扫码（如 `qrencode -t ansiutf8 '<链接>'`）。
3. 打开 `/admin/`，输入用户名、密码和验证器里的 6 位数字。会话 12 小时有效。

其他账号命令：

```bash
town-server admin create alice viewer   # 再加一个只读账号
town-server admin reset alice           # 换手机或怀疑泄露：重新生成密码和 TOTP，解除锁定，踢掉所有会话
town-server admin disable alice         # 停用并踢掉所有会话；处置记录保留。用 reset 可重新启用
```

TOTP 密钥必须以原文存在数据库里（验证时要用），所以数据库备份要按敏感数据保管。

### 3. 升级说明

第一次带后台的版本会执行迁移 `0012_admin.sql`：新建后台相关的表，把 `ledger.command_id` 改成可以为空，并加上只追加触发器。这个迁移兼容旧版本，可以照常滚动更新。滚动更新期间旧容器还在服务，它不检查冻结，所以别在发版那一两分钟里冻结账号。

## 备份与恢复

### 备份

```bash
deploy/backup.sh
```

对 `town-db` 容器执行 `pg_dump`，生成 `town-日期-时间.dump`（自定义格式，权限 600），并删掉 14 天前的备份。默认放在 `deploy/backups/`（不提交），用 `BACKUP_DIR=/srv/token-town-postgres/backups` 换目录，`KEEP_DAYS=30` 改天数。

每天 03:30 自动备份：新建 `/etc/cron.d/token-town-backup`（仓库路径按实际修改）：

```cron
30 3 * * * root BACKUP_DIR=/srv/token-town-postgres/backups /opt/token-town/deploy/backup.sh >> /srv/token-town-postgres/backups/backup.log 2>&1
```

备份只在同一台机器上不算真正的备份。定期拷到别处，例如在你自己电脑上：

```bash
rsync -av --rsync-path="sudo rsync" <服务器>:/srv/token-town-postgres/backups/ ~/token-town-backups/
```

### 恢复

恢复会覆盖当前数据库，先停掉服务：

```bash
# 方式 A
docker compose -f deploy/compose.yaml stop server
# 方式 B
sudo docker service scale token-town_server=0

docker exec -i town-db pg_restore -U town -d town --clean --if-exists --no-owner < /srv/token-town-postgres/backups/town-20261219-033000.dump

# 方式 A
docker compose -f deploy/compose.yaml start server
# 方式 B
sudo docker service scale token-town_server=1
```

建议在本机或测试服上练习一次恢复。

## 日志

```bash
docker compose -f deploy/compose.yaml logs -f server        # 方式 A 服务端
sudo docker service logs -f token-town_server                # 方式 B 服务端
sudo docker service ps token-town_server                     # 方式 B 每次更新、回滚的任务记录
docker logs token-town-edge                                  # 方式 B 入口容器
sudo tail -f /var/log/nginx/error.log                        # 反代错误
docker compose -f deploy/postgres/compose.yaml logs --since 1h   # 数据库
```

## 在 Portainer 里查看

- 命令行建的栈（`token-town-postgres`、`token-town-edge`、方式 A 的 `token-town`）显示为 **Limited**：能看、能起停单个容器，但不能在网页里改文件或重新部署。这是正常的，改配置回到命令行操作。
- 方式 B 的 `token-town` 是 Portainer 建的 Swarm 栈，能在网页里改环境变量、Pull and redeploy；Services 页面能看到 `token-town_server` 的副本、更新状态和日志。

## 常见问题

| 现象 | 处理 |
|---|---|
| `network ... declared as external, but could not be found` | 先按「一」建网络 |
| 服务一直重启，日志里连不上数据库 | 看 `town-db` 是否 healthy；`docker network inspect town-swarm`（或 `town-net`）看数据库是否在网络里；核对 `TOWN_DATABASE_URL` |
| 发布后线上版本没变 | `sudo docker service ps token-town_server` 看是否回滚了（`rollback`），再看新任务的日志 |
| 入口容器 502 | `sudo docker service ls` 看 `token-town_server` 是否 1/1；栈名必须是 `token-town`，服务在 `town-swarm` 网络里的别名是 `town-server` |
| 证书申请失败（certbot 日志里有 `challenge failed`） | 检查域名解析、80/443 是否被挡、80 是否被别的程序占用 |
| 页面能打开但不实时刷新 | nginx 反代时 `/api/v1/stream` 要 `proxy_buffering off`，用 `deploy/nginx/` 的模板 |
| GitHub 登录报回调地址不匹配 | OAuth App 的回调地址必须是 `https://<域名>/auth/github/callback`，与 `TOWN_PUBLIC_URL` 一致 |
| 要改数据库密码 | 改 `deploy/postgres/.env` 不生效。先 `docker exec -it town-db psql -U town -d town -c "ALTER USER town PASSWORD '新密码'"`，再同步改 `TOWN_DATABASE_URL` |

## 以后把数据库挪到别处

服务只认 `TOWN_DATABASE_URL`。换成另一台机器或托管 PostgreSQL 时：备份、在新库恢复、改 `TOWN_DATABASE_URL`。数据库只对服务所在机器的 IP 开放。

注意：目前 town-server 的 sqlx 没有启用 TLS，连不了要求 SSL 的数据库（多数托管库默认要求）。跨机器前要么给 sqlx 加 `tls-rustls` 特性后用 `?sslmode=require`，要么走内网或 WireGuard 之类的私有网络。

## 彻底删除

```bash
docker compose -f deploy/compose.yaml down              # 方式 A 服务
sudo docker stack rm token-town                         # 方式 B 服务（或在 Portainer 删栈）
docker compose -f deploy/edge/compose.yaml down         # 方式 B 入口容器
docker compose -f deploy/postgres/compose.yaml down     # 数据库栈，数据仍在 town-db-data 卷里
docker volume rm town-db-data                           # 删除全部游戏数据，不可恢复
```
