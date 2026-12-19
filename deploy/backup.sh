#!/usr/bin/env sh
# 备份 Token Town 数据库到 deploy/backups/，保留最近 KEEP_DAYS 天（默认 14）。
# 用法：在任意目录执行 deploy/backup.sh；cron 示例见 docs/deploy.md。
set -eu
umask 077
cd "$(dirname "$0")"
KEEP_DAYS="${KEEP_DAYS:-14}"
mkdir -p backups
chmod 700 backups
file="backups/town-$(date +%Y%m%d-%H%M%S).dump"
docker compose exec -T db pg_dump -U town -d town -Fc > "$file.part"
mv "$file.part" "$file"
find backups -name 'town-*.dump' -type f -mtime +"$KEEP_DAYS" -delete
echo "已备份到 deploy/$file（$(du -h "$file" | cut -f1)）"
