# Token Town 构建与测试入口。`just` 不带参数会列出全部命令。

# rustup 经 Homebrew 安装时不在默认 PATH，cargo 也可能只在 ~/.cargo/bin。
# 把这两个目录加到 PATH 前面（目录不存在时无害）。仅在类 Unix 上做，
# Windows 的 PATH 分隔符是 `;`，那里 CI 已自带 cargo，保持原样。
export PATH := if os_family() == "unix" { env("HOME", "") + "/.cargo/bin:/opt/homebrew/opt/rustup/bin:" + env("PATH", "") } else { env("PATH", "") }

# Windows 默认用 PowerShell；GitHub runner 自带 Git Bash，统一用 sh 保证 recipe 一致。
set windows-shell := ["sh", "-cu"]

# 本地 docker compose 数据库；可用同名环境变量覆盖（CI 指向 5432）。
export TOWN_TEST_DATABASE_URL := env("TOWN_TEST_DATABASE_URL", "postgres://town:town@127.0.0.1:55432/postgres")

# 列出全部命令
default:
    @just --list

# 提交前检查：格式、clippy、测试、网页测试与构建（不含数据库测试）
check: fmt-check clippy test assets-check web-check admin-check

# 检查 contrib/ 下的贡献素材（与 PR 自动检查同一规则，不含发布冻结与署名对照）
assets-check:
    cargo run -p town-assets --locked -- check-all

# 格式化 Rust 代码
fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets --locked -- -D warnings

# 不依赖数据库的 Rust 测试
test:
    cargo test --workspace --locked

# 网页测试与构建（缺 node_modules 时才安装依赖）
web-check:
    cd apps/web && { [ -d node_modules ] || npm ci; } && npm test && npm run build

# 运营后台前端测试与构建（缺 node_modules 时才安装依赖）
admin-check:
    cd apps/admin && { [ -d node_modules ] || npm ci; } && npm test && npm run build

# 运营后台前端开发服务器（/admin/v1 转给本机 town-server）
admin-dev:
    cd apps/admin && npm run dev

# 带 PostgreSQL 的全部测试（需先 `just db`）
test-db:
    cargo test --workspace --locked -- --include-ignored

# 启动本地 PostgreSQL（只监听 127.0.0.1:55432）
db:
    docker compose up -d

# 干净安装依赖并构建网页
web:
    cd apps/web && npm ci && npm run build

# 构建网页后启动服务端（同时托管网页）
dev: web
    cargo run -p town-server

# vite 开发服务器
web-dev:
    cd apps/web && npm run dev

# 生成一次性邀请链接
invite n="2":
    cargo run -p town-server -- invite {{n}}

# 为玩家生成一次性登录链接（15 分钟内有效）：just login-link 3
login-link id:
    cargo run -p town-server -- login-link {{id}}

# 运营屏蔽或恢复一条留言 / 手记：just moderate hide 12
moderate action id:
    cargo run -p town-server -- moderate {{action}} {{id}}

# 构建本地 MCP 适配器（产物：target/release/town-mcp，Windows 为 town-mcp.exe）
mcp-build:
    cargo build --release -p town-mcp

# 把网页「连接 AI」面板创建的凭据存入系统钥匙串（默认服务器 http://127.0.0.1:8080，可用 TOWN_SERVER_URL 覆盖）
mcp-login:
    cargo run --release -p town-mcp -- login

# 查看 town-mcp 的登录状态（不显示凭据）
mcp-status:
    cargo run --release -p town-mcp -- status

# 从系统钥匙串删除凭据
mcp-logout:
    cargo run --release -p town-mcp -- logout
