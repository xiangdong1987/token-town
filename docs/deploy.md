# 部署到自己的服务器

[开发交接](../README.md) · [GitHub 登录](github-login.md)

用 Docker Compose 在一台 Linux 服务器上跑起 Token Town：PostgreSQL 17、town-server（同时托管网页）、Caddy（自动 HTTPS）。文件都在 `deploy/` 下，镜像由仓库根目录的 `Dockerfile` 构建。

```
浏览器 ──HTTPS──> caddy :443 ──> server :8080 ──> db :5432
                  （唯一对外的容器）  （网页 + /api）   （数据卷 db-data）
```

服务器从不调用 AI 模型，也不需要任何模型密钥。

## 准备

- 一台 Linux 服务器（x86_64 或 arm64），建议 2 GB 内存以上：在服务器上编译 Rust 时内存不够会失败，见「在本机构建镜像」。
- Docker Engine 24 以上，带 `docker compose` 插件。
- 一个域名，A（或 AAAA）记录指向服务器公网 IP。
- 防火墙放行 TCP 80、443（Let's Encrypt 验证和 HTTP→HTTPS 跳转要用 80），可选 UDP 443（HTTP/3）。数据库和 8080 不对外。

## 为什么必须 HTTPS 和固定域名

- 登录状态放在 cookie 里，走公网必须加密，否则会话令牌可被截获。
- GitHub 登录的回调地址是 `<TOWN_PUBLIC_URL>/auth/github/callback`，必须与 OAuth App 里登记的完全一致，换域名就要改 App。
- `TOWN_PUBLIC_URL` 是玩家在浏览器里看到的站点地址，邀请链接和一次性登录链接也用它拼出。compose 默认取 `https://<TOWN_DOMAIN>`，一般不用单独设。末尾不要带 `/`。

Caddy 会在第一次收到请求前自动申请证书并定期续期，证书存在 `caddy-data` 卷里。

## 首次启动

```bash
git clone https://github.com/xiangdong1987/token-town.git
cd token-town
cp deploy/env.example deploy/.env
chmod 600 deploy/.env
```

编辑 `deploy/.env`：

| 变量 | 说明 |
|---|---|
| `TOWN_DOMAIN` | 站点域名，如 `town.example.com` |
| `POSTGRES_PASSWORD` | 用 `openssl rand -hex 24` 生成。只用字母数字，因为它会拼进数据库连接串 |
| `TOWN_GITHUB_CLIENT_ID` / `TOWN_GITHUB_CLIENT_SECRET` | 可选。都留空就不启用 GitHub 登录，见下文 |

`deploy/.env` 只放在服务器上，不要提交，也不要发给任何人（包括 AI）。

构建并启动：

```bash
docker compose -f deploy/compose.yaml up -d --build
docker compose -f deploy/compose.yaml ps
```

三个服务都是 `running`，server 和 db 显示 `healthy` 即可。首次启动时 server 会自动执行数据库迁移。打开 `https://<你的域名>`，并检查：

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
docker compose -f deploy/compose.yaml exec db psql -U town -d town
```

```sql
SELECT id, nickname FROM players ORDER BY id;
```

## 升级

```bash
deploy/backup.sh                                   # 先备份
git pull
docker compose -f deploy/compose.yaml up -d --build
docker image prune -f                              # 清理旧镜像
```

新版本的数据库迁移在 server 启动时自动执行，执行完才开始监听。升级期间会有几十秒打不开。迁移只向前，回退代码前先用升级前的备份恢复数据库。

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

在 `deploy/backups/` 生成 `town-日期-时间.dump`（`pg_dump` 自定义格式），并删掉 14 天前的备份（用 `KEEP_DAYS=30 deploy/backup.sh` 改天数）。该目录不提交。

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
docker compose -f deploy/compose.yaml exec -T db \
  pg_restore -U town -d town --clean --if-exists --no-owner < deploy/backups/town-20261219-040000.dump
docker compose -f deploy/compose.yaml start server
```

建议在本机或测试服上练习一次恢复，确认备份可用。

## 日志

```bash
docker compose -f deploy/compose.yaml logs -f server           # 实时看服务端
docker compose -f deploy/compose.yaml logs --since 1h caddy    # 证书、代理错误
docker compose -f deploy/compose.yaml logs db
```

Docker 默认的 json-file 日志不会自动轮转。在 `/etc/docker/daemon.json` 里设置上限后重启 Docker：

```json
{ "log-driver": "json-file", "log-opts": { "max-size": "20m", "max-file": "5" } }
```

## 常见问题

| 现象 | 处理 |
|---|---|
| 证书申请失败（caddy 日志里有 `challenge failed`） | 检查域名解析是否指向本机，80/443 是否被防火墙或云厂商安全组挡住，80 端口是否被别的程序占用 |
| 服务器上已有 nginx 占着 80/443 | 去掉 compose 里的 caddy 服务，给 server 加 `ports: ["127.0.0.1:8080:8080"]`，在 nginx 里 `proxy_pass http://127.0.0.1:8080;`，证书由 nginx 负责 |
| GitHub 登录报回调地址不匹配 | OAuth App 的回调地址必须是 `https://<TOWN_DOMAIN>/auth/github/callback`，与 `TOWN_PUBLIC_URL` 一致 |
| 改了 `.env` 没生效 | 执行 `docker compose -f deploy/compose.yaml up -d`，compose 会重建配置变了的容器 |
| `POSTGRES_PASSWORD` 改了连不上库 | 数据库密码只在首次建库时生效。要改密码先在 psql 里 `ALTER USER town PASSWORD '...'`，再改 `.env` |

## 彻底删除

```bash
docker compose -f deploy/compose.yaml down        # 停止并删除容器，数据保留在卷里
docker compose -f deploy/compose.yaml down -v     # 连数据库和证书一起删，不可恢复
```
