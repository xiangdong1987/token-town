# 部署到自己的服务器

[开发交接](../README.md) · [GitHub 登录](github-login.md)

数据库和服务分开部署，放在同一台 Linux 服务器上：

- **数据库**：PostgreSQL 17，你用 `docker run` 单独起一个容器，数据在命名卷里。升级、重启服务都不碰它。
- **服务**：town-server（同时托管网页）+ Caddy（自动 HTTPS），用 `deploy/compose.yaml` 一起起停。镜像由仓库根目录的 `Dockerfile` 构建。

两者通过一个共享的 docker 网络（默认叫 `town-net`）连接。数据库不映射任何宿主端口，只有加入这个网络的容器能连到它；Caddy 不在这个网络里。

```
浏览器 ──HTTPS──> caddy :443 ──> server :8080 ──town-net──> town-db :5432
                 └──── deploy/compose.yaml ────┘             └ docker run ┘
```

服务器从不调用 AI 模型，也不需要任何模型密钥。

## 准备

- 一台 Linux 服务器（x86_64 或 arm64），建议 2 GB 内存以上：在服务器上编译 Rust 时内存不够会失败，见「在本机构建镜像」。
- Docker Engine 24 以上，带 `docker compose` 插件。
- 一个域名，A（或 AAAA）记录指向服务器公网 IP。
- 防火墙放行 TCP 80、443（Let's Encrypt 验证和 HTTP→HTTPS 跳转要用 80），可选 UDP 443（HTTP/3）。5432 和 8080 不对外。

## 为什么必须 HTTPS 和固定域名

- 登录状态放在 cookie 里，走公网必须加密，否则会话令牌可被截获。
- GitHub 登录的回调地址是 `<TOWN_PUBLIC_URL>/auth/github/callback`，必须与 OAuth App 里登记的完全一致，换域名就要改 App。
- `TOWN_PUBLIC_URL` 是玩家在浏览器里看到的站点地址，邀请链接和一次性登录链接也用它拼出。compose 默认取 `https://<TOWN_DOMAIN>`，一般不用单独设。末尾不要带 `/`。

Caddy 会在第一次收到请求前自动申请证书并定期续期，证书存在 `caddy-data` 卷里。

## 一、起数据库

只需做一次。密码放在仓库以外的环境文件里：

```bash
git clone https://github.com/xiangdong1987/token-town.git
mkdir -p ~/town-db
cp token-town/deploy/db.env.example ~/town-db/db.env
chmod 600 ~/town-db/db.env
openssl rand -hex 24          # 生成密码，填进 ~/town-db/db.env 的 POSTGRES_PASSWORD
```

建网络、起容器：

```bash
docker network create town-net

docker run -d --name town-db \
  --network town-net \
  --restart unless-stopped \
  --env-file ~/town-db/db.env \
  -v town-db-data:/var/lib/postgresql/data \
  --health-cmd "pg_isready -U town -d town" --health-interval 10s \
  postgres:17-alpine

docker ps --filter name=town-db     # 等到 STATUS 显示 (healthy)
```

说明：

- 不加 `-p`，数据库不占宿主端口，外网和宿主机上的其他程序都连不到。需要在宿主机上用图形工具连库时，可以临时加 `-p 127.0.0.1:55432:5432`（只监听本机），用完去掉。
- `POSTGRES_PASSWORD` 只在卷第一次初始化时生效，之后改 `db.env` 没用，见「常见问题」。
- 想沿用别的项目已有的网络名或容器名也可以，在服务的 `deploy/.env` 里改 `TOWN_DB_NETWORK` 和 `TOWN_DATABASE_URL` 里的主机名即可。
- 数据库升级小版本：`docker pull postgres:17-alpine`，然后 `docker rm -f town-db` 并用同样的 `docker run` 重新起（数据在卷里不受影响）。跨大版本（17→18）要先 `pg_dump` 再导入，不能直接换镜像。

## 二、起服务

```bash
cd token-town
cp deploy/env.example deploy/.env
chmod 600 deploy/.env
```

编辑 `deploy/.env`：

| 变量 | 说明 |
|---|---|
| `TOWN_DOMAIN` | 站点域名，如 `town.example.com` |
| `TOWN_DATABASE_URL` | `postgres://town:<密码>@town-db:5432/town`，密码与 `~/town-db/db.env` 一致；`town-db` 是数据库容器名，在 `town-net` 里可直接当主机名用 |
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

只重建 server 和 caddy，数据库容器不动。新版本的数据库迁移在 server 启动时自动执行，执行完才开始监听，期间会有几十秒打不开。迁移只向前，回退代码前先用升级前的备份恢复数据库。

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

对 `town-db` 容器执行 `pg_dump`，在 `deploy/backups/` 生成 `town-日期-时间.dump`（自定义格式，权限 600），并删掉 14 天前的备份。用 `KEEP_DAYS=30` 改天数，容器名不是 `town-db` 时用 `TOWN_DB_CONTAINER=...`。该目录不提交。

每天凌晨 4 点自动备份，`crontab -e` 加一行（路径换成你的仓库位置）：

```cron
0 4 * * * /home/<用户>/token-town/deploy/backup.sh >> /home/<用户>/token-town/deploy/backups/backup.log 2>&1
```

备份只在同一台机器上不算真正的备份。定期把 `deploy/backups/` 拷到别处，例如在你自己电脑上：

```bash
rsync -av <服务器>:token-town/deploy/backups/ ~/token-town-backups/
```

### 恢复

恢复会覆盖当前数据库，先停掉 server：

```bash
docker compose -f deploy/compose.yaml stop server
docker exec -i town-db \
  pg_restore -U town -d town --clean --if-exists --no-owner < deploy/backups/town-20261219-040000.dump
docker compose -f deploy/compose.yaml start server
```

建议在本机或测试服上练习一次恢复，确认备份可用。

## 日志

```bash
docker compose -f deploy/compose.yaml logs -f server           # 实时看服务端
docker compose -f deploy/compose.yaml logs --since 1h caddy    # 证书、代理错误
docker logs --since 1h town-db                                 # 数据库
```

Docker 默认的 json-file 日志不会自动轮转。在 `/etc/docker/daemon.json` 里设置上限后重启 Docker：

```json
{ "log-driver": "json-file", "log-opts": { "max-size": "20m", "max-file": "5" } }
```

## 常见问题

| 现象 | 处理 |
|---|---|
| `docker compose up` 报 `network town-net declared as external, but could not be found` | 先按「起数据库」执行 `docker network create town-net` |
| server 一直重启，日志里连不上数据库 | `docker ps` 看 `town-db` 是否 healthy；`docker network inspect town-net` 看两个容器是否都在；核对 `TOWN_DATABASE_URL` 的主机名和密码 |
| 证书申请失败（caddy 日志里有 `challenge failed`） | 检查域名解析是否指向本机，80/443 是否被防火墙或云厂商安全组挡住，80 端口是否被别的程序占用 |
| 服务器上已有 nginx 占着 80/443 | 去掉 compose 里的 caddy 服务，给 server 加 `ports: ["127.0.0.1:8080:8080"]`，在 nginx 里 `proxy_pass http://127.0.0.1:8080;`，证书由 nginx 负责 |
| GitHub 登录报回调地址不匹配 | OAuth App 的回调地址必须是 `https://<TOWN_DOMAIN>/auth/github/callback`，与 `TOWN_PUBLIC_URL` 一致 |
| 改了 `deploy/.env` 没生效 | 执行 `docker compose -f deploy/compose.yaml up -d`，compose 会重建配置变了的容器 |
| 要改数据库密码 | 改 `db.env` 不生效。先 `docker exec -it town-db psql -U town -d town -c "ALTER USER town PASSWORD '新密码'"`，再同步改 `db.env` 和 `TOWN_DATABASE_URL`，最后 `up -d` |

## 以后把数据库挪到别处

服务只认 `TOWN_DATABASE_URL`。换成另一台机器或云厂商托管的 PostgreSQL 时：备份、在新库恢复、改 `TOWN_DATABASE_URL`，再从 compose 里去掉 `db` 网络。数据库只对服务所在机器的 IP 开放。

注意：目前 town-server 的 sqlx 没有启用 TLS，连不了要求 SSL 的数据库（多数托管库默认要求）。跨机器前要么给 `crates/town-server/Cargo.toml` 的 sqlx 加 `tls-rustls` 特性后用 `?sslmode=require`，要么让两台机器走内网或 WireGuard 之类的私有网络。

## 彻底删除

```bash
docker compose -f deploy/compose.yaml down        # 删除服务容器，证书卷保留
docker rm -f town-db                              # 删除数据库容器，数据仍在 town-db-data 卷里
docker volume rm town-db-data                     # 删除全部游戏数据，不可恢复
```
