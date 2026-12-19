#!/usr/bin/env sh
# 备份 Token Town 数据库到 BACKUP_DIR（默认 deploy/backups/），保留最近 KEEP_DAYS 天（默认 14）。
# 数据库容器名默认 town-db，可用 TOWN_DB_CONTAINER 覆盖。cron 示例见 docs/deploy.md。
set -eu
umask 077
cd "$(dirname "$0")"
KEEP_DAYS="${KEEP_DAYS:-14}"
DB_CONTAINER="${TOWN_DB_CONTAINER:-town-db}"
BACKUP_DIR="${BACKUP_DIR:-backups}"
mkdir -p "$BACKUP_DIR"
file="$BACKUP_DIR/town-$(date +%Y%m%d-%H%M%S).dump"
docker exec "$DB_CONTAINER" pg_dump -U town -d town -Fc > "$file.part"
mv "$file.part" "$file"
find "$BACKUP_DIR" -name 'town-*.dump' -type f -mtime +"$KEEP_DAYS" -delete
echo "已备份到 $file（$(du -h "$file" | cut -f1)）"
