#!/usr/bin/env sh
# 把早期单实例的 nginx 站点（proxy_pass http://127.0.0.1:8092）改成主备 upstream（8092 主、8093 备），
# 保留 certbot 加的 HTTPS 配置。已经改过的文件不会重复修改。需要 GNU sed（Ubuntu/Debian 自带）。
# 用法：sudo sh deploy/nginx/add-upstream.sh /etc/nginx/sites-available/<域名>
#       sudo nginx -t && sudo systemctl reload nginx
# 改之前的文件备份为 <文件>.bak。
set -eu
F="$1"
grep -q "upstream token_town" "$F" && { echo "已经是主备 upstream，未修改"; exit 0; }
sed -i.bak -e 's#proxy_pass http://127.0.0.1:8092;#proxy_pass http://token_town;#' \
  -e 's#^\(    client_max_body_size 2m;\)$#\1\n\n    proxy_next_upstream error timeout http_502 http_503 http_504;\n    proxy_next_upstream_tries 2;\n    proxy_connect_timeout 2s;#' "$F"
sed -i '0,/^server {/s//upstream token_town {\n    server 127.0.0.1:8092 max_fails=1 fail_timeout=5s;\n    server 127.0.0.1:8093 backup;\n}\n\nserver {/' "$F"
echo "已改为主备 upstream，原文件备份在 $F.bak"
