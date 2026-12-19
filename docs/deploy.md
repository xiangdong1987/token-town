# 部署到自己的服务器

[开发交接](../README.md) · [GitHub 登录](github-login.md)

数据库和服务是两个独立的 Compose 栈，放在同一台 Linux 服务器上，各自起停、升级：

| 栈 | 文件 | 内容 |
|---|---|---|
| `token-town-postgres` | `deploy/postgres/compose.yaml` | PostgreSQL 17，容器名 `town-db`，数据卷 `town-db-data`。升级、重启服务都不碰它 |
| `token-town` | `deploy/compose.yaml` | town-server（同时托管网页），只监听 `127.0.0.1:8092`；可选自带 Caddy。镜像由仓库根目录的 `Dockerfile` 构建 |

数据库栈创建一个共享的 docker 网络 `town-net`，服务栈里只有 server 加入它。数据库不映射任何宿主端口，外网和宿主机上的其他程序都连不到它。

对外 HTTPS 由宿主机上已有的 nginx + certbot 反代到 `127.0.0.1:8092`（推荐，和同机其他站点一致）；宿主机 80/443 空闲时，也可以启用服务栈自带的 Caddy，见「三、对外 HTTPS」。

```
浏览器 ──HTTPS──> nginx :443 ──> 127.0.0.1:8092 → server ──town-net──> town-db :5432
                 （宿主机）        └── 栈 token-town ──┘              └ 栈 token-town-postgres ┘
```

服务器从不调用 AI 模型，也不需要任何模型密钥。

## 准备

- 一台 Linux 服务器（x86_64 或 arm64），建议 2 GB 内存以上：在服务器上编译 Rust 时内存不够会失败，见「在本机构建镜像」。
- Docker Engine 24 以上，带 `docker compose` 插件。
- 一个域名，A（或 AAAA）记录指向服务器公网 IP。
- 防火墙放行 TCP 80、443（Let's Encrypt 验证和 HTTP→HTTPS 跳转要用 80），可选 UDP 443（HTTP/3）。5432 和 8092 不对外。

## 为什么必须 HTTPS 和固定域名

- 登录状态放在 cookie 里，走公网必须加密，否则会话令牌可被截获。
- GitHub 登录的回调地址是 `<TOWN_PUBLIC_URL>/auth/github/callback`，必须与 OAuth App 里登记的完全一致，换域名就要改 App。
- `TOWN_PUBLIC_URL` 是玩家在浏览器里看到的站点地址，邀请链接和一次性登录链接也用它拼出。compose 默认取 `https://<TOWN_DOMAIN>`，一般不用单独设。末尾不要带 `/`。

## 一、起数据库栈

只需做一次：

```bash
git clone https://github.com/xiangdong1987/token-town.git
cd token-town
cp deploy/postgres/env.example deploy/postgres/.env
chmod 600 deploy/postgres/.env
openssl rand -hex 24          # 生成密码，填进 deploy/postgres/.env 的 POSTGRES_PASSWORD

docker compose -f deploy/postgres/compose.yaml up -d
docker compose -f deploy/postgres/compose.yaml ps     # 等到显示 (healthy)
```

说明：

- 栈会创建网络 `town-net` 和数据卷 `town-db-data`。卷名固定，删栈（`down`）不会删数据。
- 默认不映射宿主端口。需要在宿主机上用图形工具连库时，取消 `deploy/postgres/compose.yaml` 里 `ports` 两行的注释（只监听 `127.0.0.1:55432`），用完改回。
- `POSTGRES_PASSWORD` 只在数据卷第一次初始化时生效，之后改 `.env` 没用，见「常见问题」。
- 想换网络名，两个栈的 `.env` 里都设同样的 `TOWN_DB_NETWORK`。
- 数据库升级小版本：`docker compose -f deploy/postgres/compose.yaml pull && docker compose -f deploy/postgres/compose.yaml up -d`。跨大版本（17→18）要先 `pg_dump` 再导入，不能直接换镜像。
- 不要在服务栈还连着时对数据库栈执行 `down`：网络被占用会删不掉，而且服务会断开。只停数据库用 `stop`。

## 二、起服务（命令行栈）

```bash
cd token-town
cp deploy/env.example deploy/.env
chmod 600 deploy/.env
```

编辑 `deploy/.env`：

| 变量 | 说明 |
|---|---|
| `TOWN_DOMAIN` | 站点域名，如 `town.example.com` |
| `TOWN_DATABASE_URL` | `postgres://town:<密码>@town-db:5432/town`，密码与 `deploy/postgres/.env` 一致；`town-db` 是数据库容器名，在 `town-net` 里可直接当主机名用 |
| `TOWN_DB_NETWORK` | 数据库所在网络，默认 `town-net` |
| `TOWN_GITHUB_CLIENT_ID` / `TOWN_GITHUB_CLIENT_SECRET` | 可选。都留空就不启用 GitHub 登录，见下文 |

`deploy/.env` 只放在服务器上，不要提交，也不要发给任何人（包括 AI）。

构建并启动：

```bash
docker compose -f deploy/compose.yaml up -d --build
docker compose -f deploy/compose.yaml ps
```

两个服务都是 `running`，server 显示 `healthy` 即可。server 启动时会自动执行数据库迁移；连不上数据库会退出并由 Docker 自动重启，看日志排查。打开 `https://<你的域名>`，并检查：

```bash
curl -fsS https://<你的域名>/api/v1/health
```

下文的命令都假设在仓库根目录执行。嫌 `-f deploy/compose.yaml` 太长，可以先 `cd deploy`，之后直接写 `docker compose ...`。

## 二（另一种）、用 Portainer 部署服务：主备、触发式无损升级

town.xfuteam.com 用的是这种方式。镜像由 GitHub Actions 构建，Portainer 拉镜像部署，服务器上不编译。数据库仍是上面的命令行栈。和命令行服务栈二选一，不要同时起。

### 结构

同一个 `deploy/portainer-stack.yml` 在 Portainer 里建两个栈：

| 栈 | 容器 | 端口 | 角色 |
|---|---|---|---|
| `token-town-blue` | `token-town-blue` | `127.0.0.1:8092` | 主，平时所有请求都到这里 |
| `token-town-green` | `token-town-green` | `127.0.0.1:8093` | 热备，nginx 里标为 `backup` |

nginx 只在 blue 连不上时把请求转给 green（模板见 `deploy/nginx/`）。实时推送在进程内广播，所以同一时间只能有一个实例接流量，不能改成两个都接。

### 镜像标签

| 时机 | 推送的标签 | 线上 |
|---|---|---|
| 合并到 `main` | `sha-<提交前 7 位>`、`main` | 不变 |
| 手动「发布」 | `sha-<提交前 7 位>`、`latest` | 按下文无损升级 |

两个栈都用 `latest`，所以只有手动发布才会改变线上版本；平时重启容器也不会换版本。

### 发布（触发式）

GitHub → Actions → image → Run workflow，`ref` 填 `main`（或某个提交号）。流程：

1. 构建所选提交，推送并把 `latest` 指向它。
2. 调 blue 的 webhook：Portainer 拉新镜像、重建 blue。这期间 nginx 把请求转给 green（旧版本），玩家无感知。
3. 轮询 `<SITE_URL>/api/v1/health`，等返回的 `version` 变成这次的提交号（最多 5 分钟）。超时就失败退出，**不动 green**，线上继续由旧版本服务，到 Portainer 看 blue 的日志。
4. 调 green 的 webhook，green 也换成新版本。

**回滚**：同样 Run workflow，`ref` 填之前的提交号。

不经过 GitHub 时也可以在 Portainer 里手动做：先对 `token-town-blue` 点 Pull and redeploy，等 `curl https://<域名>/api/v1/health` 返回新的 `version`，再对 `token-town-green` 做一次。

**数据库迁移**：新版本的 blue 启动时执行迁移，而旧版本的 green 还在服务，所以迁移必须兼容旧代码（只加表、加可空列、加索引；删列或改名分两次发布）。做不到兼容的迁移会有短暂错误，发布前在 PR 里说明。

### 健康检查

- 镜像和栈文件都带健康检查（`/api/v1/health`），Portainer 里显示 healthy / unhealthy，起不来的容器会被自动重启。
- `/api/v1/health` 返回 `{"status":"ok","rulesVersion":1,"version":"<提交号>"}`，发布流程据 `version` 判断新版本是否上线。
- 服务端收到停止信号后不再接受新连接，处理完进行中的请求再退出（最多 15 秒），nginx 把新请求转给另一个实例。

### 一次性配置

1. **镜像包可见性**：第一次推送镜像后，到 GitHub 的 Packages → token-town → Package settings 把可见性改成 Public（仓库本身公开）；或者在 Portainer → Registries 里配好 GHCR 账号。
2. **建两个栈**：Portainer → Stacks → Add stack，选 Repository，两个栈除名字和下表三个变量外完全相同：
   - Repository URL：`https://github.com/xiangdong1987/token-town`
   - Repository reference：`refs/heads/main`
   - Compose path：`deploy/portainer-stack.yml`
   - GitOps updates：打开 **Webhook**，打开 **Re-pull image**（不要开定时轮询，否则就不是触发式了）
   - Environment variables：

     | 变量 | blue | green |
     |---|---|---|
     | `TOWN_INSTANCE` | `blue` | `green` |
     | `TOWN_HOST_PORT` | `8092` | `8093` |
     | `TOWN_DATABASE_URL` | `postgres://town:<密码>@town-db:5432/town` | 同左 |
     | `TOWN_PUBLIC_URL` | `https://town.xfuteam.com` | 同左 |
     | `TOWN_GITHUB_CLIENT_ID` / `TOWN_GITHUB_CLIENT_SECRET` | 可选 | 同左 |

3. **GitHub 仓库**：Settings → Secrets and variables → Actions，加 secret `PORTAINER_WEBHOOK_BLUE`、`PORTAINER_WEBHOOK_GREEN`（两个栈各自的 webhook 地址），加变量 `SITE_URL=https://town.xfuteam.com`。
4. **nginx** 用 `deploy/nginx/` 里带 `upstream` 的模板（见下文「对外 HTTPS」）。

运营命令在 blue 里执行：

```bash
sudo docker exec token-town-blue town-server invite 3
sudo docker exec token-town-blue town-server login-link 12
```

## 三、对外 HTTPS

### 用宿主机 nginx（推荐）

模板在 `deploy/nginx/town.example.com`，已经处理好实时刷新用的 SSE 长连接（`/api/v1/stream` 不缓冲、超时 1 小时）。把文件名和 `server_name` 换成你的域名：

```bash
D=town.example.com
sed "s/town.example.com/$D/g" deploy/nginx/town.example.com | sudo tee /etc/nginx/sites-available/$D >/dev/null
sudo ln -s ../sites-available/$D /etc/nginx/sites-enabled/
sudo nginx -t && sudo systemctl reload nginx
sudo certbot --nginx -d $D --redirect
```

certbot 会给站点补上 443 和 HTTP→HTTPS 跳转，并由 `certbot.timer` 自动续期。模板里的 `upstream` 以 8092 为主、8093 为备，对应 Portainer 的 blue / green；只跑命令行服务栈时备用那行连不上也没关系。改了端口的话模板要跟着改。

### 用自带的 Caddy（宿主机 80/443 空闲时）

在 `deploy/.env` 里加 `COMPOSE_PROFILES=caddy`，再 `docker compose -f deploy/compose.yaml up -d`。Caddy 在第一次收到请求前自动申请证书并定期续期，证书存在 `caddy-data` 卷里。

## GitHub 登录（可选）

1. GitHub → Settings → Developer settings → OAuth Apps → New OAuth App。
2. Homepage URL 填 `https://<你的域名>`，Authorization callback URL 填 `https://<你的域名>/auth/github/callback`。
3. 把 Client ID 和生成的 Client secret 填进服务器上的 `deploy/.env`。
4. `docker compose -f deploy/compose.yaml up -d` 让 server 读到新配置。

细节与运营处理见 [github-login.md](github-login.md)。

## 运营命令

运营命令在运行中的 server 容器里执行，自动使用容器的数据库连接和 `TOWN_PUBLIC_URL`：

```bash
# 生成 3 个一次性邀请链接
docker compose -f deploy/compose.yaml exec server town-server invite 3

# 为玩家 12 生成一次性登录链接（15 分钟内有效，用一次作废）
docker compose -f deploy/compose.yaml exec server town-server login-link 12

# 屏蔽 / 恢复一条留言或手记
docker compose -f deploy/compose.yaml exec server town-server moderate hide 34
docker compose -f deploy/compose.yaml exec server town-server moderate show 34
```

邀请和登录链接要私下发给本人。查玩家 id、直接看数据库：

```bash
docker exec -it town-db psql -U town -d town
```

```sql
SELECT id, nickname FROM players ORDER BY id;
```

## 升级服务

```bash
deploy/backup.sh                                   # 先备份
git pull
docker compose -f deploy/compose.yaml up -d --build
docker image prune -f                              # 清理旧镜像
```

只重建服务栈，数据库容器不动。新版本的数据库迁移在 server 启动时自动执行，执行完才开始监听，期间会有几十秒打不开。迁移只向前，回退代码前先用升级前的备份恢复数据库。

## 在本机构建镜像（服务器内存小时）

不经过镜像仓库，直接把镜像传到服务器。服务器是 x86_64 时：

```bash
docker build --platform linux/amd64 -t token-town:latest .
docker save token-town:latest | gzip | ssh <服务器> 'gunzip | docker load'
```

然后在服务器上不带 `--build` 启动：`docker compose -f deploy/compose.yaml up -d`。服务器是 arm64 时把 `linux/amd64` 换成 `linux/arm64`。在 Apple Silicon 上交叉构建 amd64 会很慢。

## 备份与恢复

### 备份

```bash
deploy/backup.sh
```

对 `town-db` 容器执行 `pg_dump`，生成 `town-日期-时间.dump`（自定义格式，权限 600），并删掉 14 天前的备份。默认放在 `deploy/backups/`（不提交），用 `BACKUP_DIR=/srv/token-town-postgres/backups` 换目录，`KEEP_DAYS=30` 改天数，容器名不是 `town-db` 时用 `TOWN_DB_CONTAINER=...`。

每天 03:30 自动备份：用 root 的 cron（docker 需要 root 或 docker 组），新建 `/etc/cron.d/token-town-backup`（仓库路径按实际修改）：

```cron
30 3 * * * root BACKUP_DIR=/srv/token-town-postgres/backups /opt/token-town/deploy/backup.sh >> /srv/token-town-postgres/backups/backup.log 2>&1
```

备份只在同一台机器上不算真正的备份。定期把备份目录拷到别处，例如在你自己电脑上：

```bash
rsync -av --rsync-path="sudo rsync" <服务器>:/srv/token-town-postgres/backups/ ~/token-town-backups/
```

### 恢复

恢复会覆盖当前数据库，先停掉 server：

```bash
docker compose -f deploy/compose.yaml stop server
docker exec -i town-db \
  pg_restore -U town -d town --clean --if-exists --no-owner < /srv/token-town-postgres/backups/town-20261219-033000.dump
docker compose -f deploy/compose.yaml start server
```

建议在本机或测试服上练习一次恢复，确认备份可用。

## 日志

```bash
docker compose -f deploy/compose.yaml logs -f server           # 实时看服务端
sudo tail -f /var/log/nginx/error.log                          # 反代错误（用 nginx 时）
docker compose -f deploy/compose.yaml logs --since 1h caddy    # 证书、代理错误（用 Caddy 时）
docker compose -f deploy/postgres/compose.yaml logs --since 1h   # 数据库
```

Docker 默认的 json-file 日志不会自动轮转。在 `/etc/docker/daemon.json` 里设置上限后重启 Docker：

```json
{ "log-driver": "json-file", "log-opts": { "max-size": "20m", "max-file": "5" } }
```

## 在 Portainer 里查看

两个栈在 Portainer 的 Stacks 列表里显示为 `token-town` 和 `token-town-postgres`，类型 Compose。点进去能看到各自的容器，容器页面的 Logs、Stats、Console 都能用。

因为栈是在命令行用 `docker compose` 建的，Portainer 会标成 **Limited**：只能看、能起停单个容器，但不能在网页里改 compose 文件或重新部署。这是正常的，和 xalfred 那个栈一样。改配置、升级都回到命令行按本文操作，不要在 Portainer 里删栈或重建容器，否则 `.env` 里的配置不会被带上。

## 常见问题

| 现象 | 处理 |
|---|---|
| `docker compose up` 报 `network town-net declared as external, but could not be found` | 先起数据库栈，网络由它创建 |
| server 一直重启，日志里连不上数据库 | `docker ps` 看 `town-db` 是否 healthy；`docker network inspect town-net` 看两个容器是否都在；核对 `TOWN_DATABASE_URL` 的主机名和密码 |
| 证书申请失败（certbot 或 caddy 日志里有 `challenge failed`） | 检查域名解析是否指向本机，80/443 是否被防火墙或云厂商安全组挡住，80 端口是否被别的程序占用 |
| 页面能打开但不实时刷新 | nginx 反代时 `/api/v1/stream` 要 `proxy_buffering off`，用 `deploy/nginx/` 的模板 |
| `127.0.0.1:8092` 被占用 | 在 `deploy/.env` 设 `TOWN_HOST_PORT=其他端口`，nginx 站点里同步改 |
| GitHub 登录报回调地址不匹配 | OAuth App 的回调地址必须是 `https://<TOWN_DOMAIN>/auth/github/callback`，与 `TOWN_PUBLIC_URL` 一致 |
| 改了 `deploy/.env` 没生效 | 执行 `docker compose -f deploy/compose.yaml up -d`，compose 会重建配置变了的容器 |
| 要改数据库密码 | 改 `deploy/postgres/.env` 不生效。先 `docker exec -it town-db psql -U town -d town -c "ALTER USER town PASSWORD '新密码'"`，再同步改两个 `.env`，最后服务栈 `up -d` |

## 以后把数据库挪到别处

服务只认 `TOWN_DATABASE_URL`。换成另一台机器或云厂商托管的 PostgreSQL 时：备份、在新库恢复、改 `TOWN_DATABASE_URL`，再从 compose 里去掉 `db` 网络。数据库只对服务所在机器的 IP 开放。

注意：目前 town-server 的 sqlx 没有启用 TLS，连不了要求 SSL 的数据库（多数托管库默认要求）。跨机器前要么给 `crates/town-server/Cargo.toml` 的 sqlx 加 `tls-rustls` 特性后用 `?sslmode=require`，要么让两台机器走内网或 WireGuard 之类的私有网络。

## 彻底删除

```bash
docker compose -f deploy/compose.yaml down              # 删除服务栈，证书卷保留
docker compose -f deploy/postgres/compose.yaml down     # 删除数据库栈和 town-net，数据仍在 town-db-data 卷里
docker volume rm town-db-data                           # 删除全部游戏数据，不可恢复
```
