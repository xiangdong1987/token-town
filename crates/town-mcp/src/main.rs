//! `town-mcp`：Token Town 本地 MCP 适配器。
//!
//! - `town-mcp`（或 `town-mcp serve`）：作为 MCP stdio 服务运行，供 AI 客户端启动。
//! - `town-mcp login`：从标准输入读入 AI 凭据（终端里不回显），用 `GET /me` 校验后存入系统钥匙串。
//! - `town-mcp logout`：从系统钥匙串删除凭据。
//! - `town-mcp status`：服务器地址、是否已登录、凭据是否有效。从不显示凭据。
//!
//! 服务器地址：`--server <url>` 或环境变量 `TOWN_SERVER_URL`，默认 `http://127.0.0.1:8080`。

use std::io::{BufRead, IsTerminal};
use std::process::ExitCode;
use std::sync::Arc;

use rmcp::ServiceExt;
use town_mcp::client::{TownClient, check_server};
use town_mcp::token::{
    KEYRING_SERVICE, KeyringToken, StaticToken, TokenError, TokenSource, extract_token,
    looks_like_token,
};
use town_mcp::tools::TownTools;
use town_mcp::{DEFAULT_SERVER, SERVER_ENV};

const USAGE: &str = "用法：town-mcp [--server <地址>] [serve | login | logout | status]

  （无子命令）或 serve  作为 MCP stdio 服务运行，供 AI 客户端（如 Claude Code）启动
  login                从标准输入读入 AI 凭据（终端里不回显），校验后存入系统钥匙串
  logout               从系统钥匙串删除凭据
  status               显示服务器地址、是否已登录、凭据是否有效（不显示凭据）

服务器地址也可用环境变量 TOWN_SERVER_URL 设置，默认 http://127.0.0.1:8080。
凭据只存在系统钥匙串里，不要写进 AI 客户端的配置文件或提示词。";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Serve,
    Login,
    Logout,
    Status,
    Help,
}

/// 解析命令行：返回（服务器地址, 子命令）。
fn parse_args(
    args: impl IntoIterator<Item = String>,
    env_server: Option<String>,
) -> Result<(String, Command), String> {
    let mut server = env_server.filter(|s| !s.trim().is_empty());
    let mut command = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let cmd = match arg.as_str() {
            "--server" => {
                server = Some(args.next().ok_or("--server 后面需要服务器地址")?);
                continue;
            }
            s if s.starts_with("--server=") => {
                server = Some(s["--server=".len()..].to_owned());
                continue;
            }
            "-h" | "--help" | "help" => Command::Help,
            "serve" => Command::Serve,
            "login" => Command::Login,
            "logout" => Command::Logout,
            "status" => Command::Status,
            other => return Err(format!("不认识的参数：{other}")),
        };
        if command.replace(cmd).is_some() {
            return Err("只能给一个子命令".into());
        }
    }
    let server = check_server(server.as_deref().unwrap_or(DEFAULT_SERVER))?;
    Ok((server, command.unwrap_or(Command::Serve)))
}

#[tokio::main]
async fn main() -> ExitCode {
    let (server, command) =
        match parse_args(std::env::args().skip(1), std::env::var(SERVER_ENV).ok()) {
            Ok(parsed) => parsed,
            Err(e) => {
                eprintln!("{e}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        };
    let result = match command {
        Command::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Command::Serve => serve(&server).await,
        Command::Login => login(&server).await,
        Command::Logout => logout(&server),
        Command::Status => status(&server).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// MCP stdio 服务。标准输出只用于协议消息。没登录也能启动，工具调用时返回「未登录」错误。
async fn serve(server: &str) -> Result<(), String> {
    let token = Arc::new(KeyringToken::new(server));
    let tools = TownTools::new(TownClient::new(server, token).map_err(|e| e.to_string())?);
    let running = tools
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|e| format!("MCP 服务启动失败：{e}"))?;
    running
        .waiting()
        .await
        .map_err(|e| format!("MCP 服务异常退出：{e}"))?;
    Ok(())
}

/// 终端里用不回显的方式读；管道输入则读第一行。
fn read_token() -> Result<String, String> {
    let raw = if std::io::stdin().is_terminal() {
        rpassword::prompt_password("粘贴网页「连接 AI」面板给出的凭据（输入不回显），回车结束：")
            .map_err(|e| format!("读取凭据失败：{e}"))?
    } else {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| format!("读取凭据失败：{e}"))?;
        line
    };
    Ok(extract_token(&raw))
}

async fn login(server: &str) -> Result<(), String> {
    let token = read_token()?;
    if !looks_like_token(&token) {
        return Err(
            "凭据格式不对：应为 tt_ 开头、共 67 个字符。请从网页「连接 AI」面板重新复制。".into(),
        );
    }
    let check = TownClient::new(server, Arc::new(StaticToken::new(token.clone())))
        .map_err(|e| e.to_string())?;
    let me = check
        .me()
        .await
        .map_err(|e| format!("凭据校验失败（{server}）：{e}"))?;
    KeyringToken::new(server)
        .store(&token)
        .map_err(|e| e.to_string())?;
    let nickname = me["player"]["nickname"].as_str().unwrap_or("?");
    println!("已登录 {server}，玩家：{nickname}。凭据已存入系统钥匙串（服务 {KEYRING_SERVICE}）。");
    Ok(())
}

fn logout(server: &str) -> Result<(), String> {
    let removed = KeyringToken::new(server)
        .delete()
        .map_err(|e| e.to_string())?;
    if removed {
        println!(
            "已从系统钥匙串删除 {server} 的凭据。要让凭据立即失效，请同时在网页「连接 AI」面板撤销它。"
        );
    } else {
        println!("系统钥匙串里没有 {server} 的凭据。");
    }
    Ok(())
}

async fn status(server: &str) -> Result<(), String> {
    println!("服务器：{server}");
    let keyring = Arc::new(KeyringToken::new(server));
    match keyring.token() {
        Err(TokenError::Missing) => {
            println!("未登录：运行 `town-mcp login` 粘贴网页「连接 AI」面板创建的凭据。");
            return Err("未登录".into());
        }
        Err(e) => return Err(e.to_string()),
        Ok(_) => println!("已登录：凭据存于系统钥匙串（服务 {KEYRING_SERVICE}）。"),
    }
    let client = TownClient::new(server, keyring).map_err(|e| e.to_string())?;
    match client.me().await {
        Ok(me) => {
            let nickname = me["player"]["nickname"].as_str().unwrap_or("?");
            println!("凭据有效，玩家：{nickname}。");
            Ok(())
        }
        Err(e) => Err(format!("凭据不可用：{e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn defaults_to_serve_on_local_server() {
        assert_eq!(
            parse_args(args(&[]), None).unwrap(),
            (DEFAULT_SERVER.to_owned(), Command::Serve)
        );
    }

    #[test]
    fn server_from_flag_beats_env() {
        let env = Some("http://localhost:1".to_owned());
        assert_eq!(
            parse_args(args(&["status"]), env.clone()).unwrap(),
            ("http://localhost:1".to_owned(), Command::Status)
        );
        assert_eq!(
            parse_args(
                args(&["--server", "https://town.example/", "login"]),
                env.clone()
            )
            .unwrap(),
            ("https://town.example".to_owned(), Command::Login)
        );
        assert_eq!(
            parse_args(args(&["logout", "--server=http://127.0.0.1:2"]), env).unwrap(),
            ("http://127.0.0.1:2".to_owned(), Command::Logout)
        );
    }

    #[test]
    fn rejects_bad_args() {
        assert!(parse_args(args(&["confirm"]), None).is_err());
        assert!(parse_args(args(&["login", "logout"]), None).is_err());
        assert!(parse_args(args(&["--server"]), None).is_err());
        assert!(parse_args(args(&["--server", "ftp://x"]), None).is_err());
        assert!(parse_args(args(&["--server", "http://town.example", "login"]), None).is_err());
    }
}
