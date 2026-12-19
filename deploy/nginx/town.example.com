# 宿主机 nginx 反代 Token Town 的站点模板。把文件名和 server_name 换成你的域名：
#   sudo cp deploy/nginx/town.example.com /etc/nginx/sites-available/town.example.com
#   sudo ln -s ../sites-available/town.example.com /etc/nginx/sites-enabled/
#   sudo nginx -t && sudo systemctl reload nginx
# 再签证书（会自动补 443 server 块和 HTTP→HTTPS 跳转）：
#   sudo certbot --nginx -d town.example.com --redirect

# 反代到 127.0.0.1:8092：命令行服务栈的 town-server，或 Swarm 部署时的入口容器 token-town-edge。
# 端口改过的话这里两处 proxy_pass 跟着改。
server {
    listen 80;
    listen [::]:80;
    server_name town.example.com;

    client_max_body_size 2m;

    # 实时刷新用的 SSE 长连接：不缓冲，超时长于服务端 25 秒的心跳。
    location = /api/v1/stream {
        proxy_pass http://127.0.0.1:8092;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header Connection "";
        proxy_buffering off;
        proxy_cache off;
        proxy_read_timeout 1h;
    }

    location / {
        proxy_pass http://127.0.0.1:8092;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_read_timeout 60s;
    }
}
