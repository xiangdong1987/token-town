# syntax=docker/dockerfile:1
# Token Town 生产镜像：town-server（release）+ 构建好的网页 + 运营后台前端。
# 运营后台默认不挂载：设置 TOWN_ADMIN_DIR=/app/admin 才在 /admin/ 提供页面（见 docs/deploy.md）。
# 构建：在仓库根目录执行 `docker build -t token-town .`，或用 deploy/compose.yaml。

# ---- 网页 ----
FROM node:20-bookworm-slim AS web
WORKDIR /src/apps/web
COPY apps/web/package.json apps/web/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY apps/web/ ./
# 构建前的脚本读 ../../contrib（即 /src/contrib），把贡献素材并入网页
COPY contrib /src/contrib
RUN npm run build

# ---- 运营后台前端（apps/admin） ----
FROM node:20-bookworm-slim AS admin
WORKDIR /src/apps/admin
COPY apps/admin/package.json apps/admin/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY apps/admin/ ./
RUN npm run build

# ---- 服务端 ----
# 版本与 rust-toolchain.toml 一致，rustup 不必再下载工具链。
FROM rust:1.100.1-slim-bookworm AS server
WORKDIR /src
COPY rust-toolchain.toml Cargo.toml Cargo.lock ./
COPY .cargo ./.cargo
COPY crates ./crates
# 玩家贡献素材目录：town-core 构建时读入目录表，town-assets 编译时嵌入调色板。
COPY contrib ./contrib
# 迁移文件在编译时由 sqlx::migrate!() 嵌入二进制。
# BUILD_SHA 写进二进制，健康检查返回它（发布流程据此确认新版本已上线）。
ARG BUILD_SHA=dev
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    TOWN_BUILD_SHA="$BUILD_SHA" cargo build --release --locked -p town-server \
    && cp target/release/town-server /usr/local/bin/town-server

# ---- 运行 ----
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin town
COPY --from=server /usr/local/bin/town-server /usr/local/bin/town-server
COPY --from=web /src/apps/web/dist /app/web
COPY --from=admin /src/apps/admin/dist /app/admin
WORKDIR /app
USER town
ENV TOWN_ADDR=0.0.0.0:8080 \
    TOWN_WEB_DIR=/app/web
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/v1/health || exit 1
ENTRYPOINT ["town-server"]
