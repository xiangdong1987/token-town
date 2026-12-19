# 宿主机 nginx 反代 Token Town 的站点模板。把文件名和 server_name 换成你的域名：
#   sudo cp deploy/nginx/town.example.com /etc/nginx/sites-available/town.example.com
#   sudo ln -s ../sites-available/town.example.com /etc/nginx/sites-enabled/
#   sudo nginx -t && sudo systemctl reload nginx
# 再签证书（会自动补 443 server 块和 HTTP→HTTPS 跳转）：
#   sudo certbot --nginx -d town.example.com --redirect

# 主备：平时只用 8092（blue）；它连不上或重启时自动转到 8093（green）。
# 实时推送在进程内广播，不能让两个实例同时接流量，所以用 backup 而不是轮询。
# 只跑一个实例（命令行栈）时，backup 那行连不上也没关系。
upstream token_town {
    server 127.0.0.1:8092 max_fails=1 fail_timeout=5s;
    server 127.0.0.1:8093 backup;
}

server {
    listen 80;
    listen [::]:80;
    server_name town.example.com;

    client_max_body_size 2m;

    # 连不上、连接被重置或 502/503/504 时换另一个实例重试。
    # 请求还没发出去（连接被拒）时 POST 也会重试；已经发出去的 POST 不重试，避免重复执行。
    proxy_next_upstream error timeout http_502 http_503 http_504;
    proxy_next_upstream_tries 2;
    proxy_connect_timeout 2s;

    # 实时刷新用的 SSE 长连接：不缓冲，超时长于服务端 25 秒的心跳。
    location = /api/v1/stream {
        proxy_pass http://token_town;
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
        proxy_pass http://token_town;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_read_timeout 60s;
    }
}
