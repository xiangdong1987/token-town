//! 回环地址的游戏服务器客户端不走系统代理：远程 MCP 回调本机时，玩家的 Bearer 不能明文发给
//! `HTTP_PROXY` / `ALL_PROXY` 指向的代理（T10）。
//!
//! 代理环境变量是进程级的，而且本仓库禁止 unsafe（`set_var` 需要 unsafe），所以测试把自己作为子进程
//! 再跑一遍，只给子进程设代理变量。

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;

use town_tools::client::TownClient;
use town_tools::token::StaticToken;

const CHILD: &str = "TOWN_TOOLS_NO_PROXY_CHILD";
/// 没有任何服务监听的地址：请求若走代理就会连接失败。
const DEAD_PROXY: &str = "http://127.0.0.1:9";

#[test]
fn loopback_client_ignores_proxy_env() {
    if std::env::var_os(CHILD).is_some() {
        child();
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = Command::new(exe)
        .args([
            "--exact",
            "loopback_client_ignores_proxy_env",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("HTTP_PROXY", DEAD_PROXY)
        .env("http_proxy", DEAD_PROXY)
        .env("ALL_PROXY", DEAD_PROXY)
        .env("all_proxy", DEAD_PROXY)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "子进程失败：\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// 子进程：起一个回环小服务器，客户端请求必须直接到达它。
fn child() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap();
        let request = String::from_utf8_lossy(&buf[..n]).into_owned();
        let body = r#"{"player":{"nickname":"阿橘"}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        request
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = TownClient::new(
        &format!("http://127.0.0.1:{port}"),
        Arc::new(StaticToken::new("tt_secret")),
    )
    .unwrap();
    let me = rt.block_on(client.me()).expect("请求应直接到达本机服务");
    assert_eq!(me["player"]["nickname"], "阿橘");
    let request = server.join().unwrap();
    // 直连时请求行是路径形式；走代理才会是完整 URL。
    assert!(request.starts_with("GET /api/v1/me "), "{request}");
}
