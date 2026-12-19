//! 调用 town-server 公开接口的 HTTP 客户端。只用 AI 允许的接口（只读 + 提交 / 查询提案），
//! 没有确认、拒绝或任何直接改变游戏状态的方法。不连数据库。

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::Value;

use crate::token::{TokenError, TokenSource, normalize_server};

const TIMEOUT: Duration = Duration::from_secs(30);

/// 请求失败。Display 只含服务器给的 code / message 或网络错误描述，从不含令牌。
#[derive(Debug)]
pub enum ClientError {
    /// 取不到令牌（未登录或钥匙串不可用）。
    Token(TokenError),
    /// 服务器返回的业务错误 `{code, message, index}`。
    Api {
        status: u16,
        code: String,
        message: String,
        index: Option<u64>,
    },
    /// 连不上服务器或响应不是预期的 JSON。
    Transport(String),
    /// 服务器地址不合规或客户端初始化失败。
    Config(String),
    /// 本地预检未通过（例如作品超限、伪 PNG），请求没有发出。信息不含提交的内容。
    Invalid(String),
}

impl ClientError {
    /// 稳定的错误码：服务器错误用服务器的 code。
    pub fn code(&self) -> &str {
        match self {
            ClientError::Token(TokenError::Missing | TokenError::MissingBearer) => "NOT_LOGGED_IN",
            ClientError::Token(TokenError::Store(_)) => "KEYCHAIN_UNAVAILABLE",
            ClientError::Api { code, .. } => code,
            ClientError::Transport(_) => "SERVER_UNREACHABLE",
            ClientError::Config(_) => "INVALID_SERVER",
            ClientError::Invalid(_) => "BAD_REQUEST",
        }
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::Token(e) => write!(f, "{e}"),
            ClientError::Api { code, message, .. } => write!(f, "{code}：{message}"),
            ClientError::Transport(e) => write!(f, "无法访问游戏服务器：{e}"),
            ClientError::Config(e) | ClientError::Invalid(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ClientError {}

pub type ClientResult<T> = Result<T, ClientError>;

/// 一个游戏服务器的客户端。
#[derive(Clone)]
pub struct TownClient {
    http: reqwest::Client,
    base: String,
    token: Arc<dyn TokenSource>,
}

impl TownClient {
    /// 建客户端。服务器地址不合规（见 [`check_server`]）或 TLS 初始化失败时返回错误，不 panic。
    pub fn new(server: &str, token: Arc<dyn TokenSource>) -> ClientResult<Self> {
        let base = check_server(server).map_err(ClientError::Config)?;
        install_tls_provider();
        let mut builder = reqwest::Client::builder()
            .timeout(TIMEOUT)
            // 不跟随重定向：Bearer 令牌只发给配置的服务器。
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("town-mcp/", env!("CARGO_PKG_VERSION")));
        // 本机回环地址不走系统代理（HTTP_PROXY / ALL_PROXY）：http 明文令牌只能留在本机。
        // 远程 MCP 回调 127.0.0.1 时尤其要紧（T10）。
        let host = reqwest::Url::parse(&base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        if is_loopback(&host) {
            builder = builder.no_proxy();
        }
        let http = builder
            .build()
            .map_err(|e| ClientError::Config(format!("HTTP 客户端初始化失败：{e}")))?;
        Ok(TownClient { http, base, token })
    }

    /// 换一个令牌来源，共用同一个 `reqwest::Client` 与服务器地址（远程 MCP 按请求取令牌用）。
    pub fn with_token(&self, token: Arc<dyn TokenSource>) -> TownClient {
        TownClient {
            http: self.http.clone(),
            base: self.base.clone(),
            token,
        }
    }

    pub fn server(&self) -> &str {
        &self.base
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, i64)],
        body: Option<&Value>,
    ) -> ClientResult<Value> {
        let token = self.token.token().map_err(ClientError::Token)?;
        let mut req = self
            .http
            .request(method, format!("{}/api/v1{path}", self.base))
            .bearer_auth(token);
        if !query.is_empty() {
            req = req.query(query);
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        let res = req
            .send()
            .await
            .map_err(|e| ClientError::Transport(e.without_url().to_string()))?;
        let status = res.status();
        let bytes = res
            .bytes()
            .await
            .map_err(|e| ClientError::Transport(e.without_url().to_string()))?;
        let json: Option<Value> = serde_json::from_slice(&bytes).ok();
        if status.is_success() {
            return json.ok_or_else(|| ClientError::Transport("服务器返回的不是 JSON".into()));
        }
        Err(api_error(status, json))
    }

    async fn get(&self, path: &str, query: &[(&str, i64)]) -> ClientResult<Value> {
        self.send(Method::GET, path, query, None).await
    }

    /// `GET /me`：自己的昵称、世界日、余额与岛。
    pub async fn me(&self) -> ClientResult<Value> {
        self.get("/me", &[]).await
    }

    /// `GET /islands`：世界目录，按岛编号分页。
    pub async fn islands(&self, after: Option<i64>) -> ClientResult<Value> {
        self.get("/islands", &opt("after", after)).await
    }

    /// `GET /islands/{id}`；`at_seq` 给出时为第 n 条事件之后的只读快照。
    pub async fn island(&self, id: i64, at_seq: Option<i64>) -> ClientResult<Value> {
        self.get(&format!("/islands/{id}"), &opt("atSeq", at_seq))
            .await
    }

    /// `GET /islands/{id}/events`：岛史，按序号分页。
    pub async fn events(&self, id: i64, after_seq: Option<i64>) -> ClientResult<Value> {
        self.get(
            &format!("/islands/{id}/events"),
            &opt("afterSeq", after_seq),
        )
        .await
    }

    /// `GET /islands/{id}/guestbook`：签名簿最新一页（隐藏的只有占位符）。
    pub async fn guestbook(&self, id: i64) -> ClientResult<Value> {
        self.get(&format!("/islands/{id}/guestbook"), &[]).await
    }

    /// `GET /chronicle`：世界镇志。
    pub async fn chronicle(&self, before: Option<i64>) -> ClientResult<Value> {
        self.get("/chronicle", &opt("before", before)).await
    }

    /// `POST /proposals`：提交提案，只会得到待确认状态；须玩家在网页确认。
    pub async fn propose(&self, body: &Value) -> ClientResult<Value> {
        self.send(Method::POST, "/proposals", &[], Some(body)).await
    }

    /// `GET /islands/{id}/artifact`：岛上展位当前的 `{revision, artifact}`。
    pub async fn artifact(&self, id: i64) -> ClientResult<Value> {
        self.get(&format!("/islands/{id}/artifact"), &[]).await
    }

    /// `GET /proposals/{id}`：查看自己的提案。
    pub async fn proposal(&self, id: i64) -> ClientResult<Value> {
        self.get(&format!("/proposals/{id}"), &[]).await
    }
}

/// 检查并规范化服务器地址：https 任意主机；http 只允许本机回环（127.0.0.1、localhost、::1），
/// 以免令牌明文经过网络。返回去掉末尾 `/` 的地址。
pub fn check_server(raw: &str) -> Result<String, String> {
    let server = normalize_server(raw);
    let url =
        reqwest::Url::parse(&server).map_err(|e| format!("服务器地址无效：{server}（{e}）"))?;
    let host = url.host_str().unwrap_or_default();
    match url.scheme() {
        "https" if !host.is_empty() => Ok(server),
        "http" if is_loopback(host) => Ok(server),
        "http" => Err(format!(
            "不安全的服务器地址：{server}。凭据不能明文发往其他主机，请用 https://（http:// 只允许 127.0.0.1、localhost、[::1]）"
        )),
        _ => Err(format!(
            "服务器地址需以 https:// 开头（本机可用 http://127.0.0.1）：{server}"
        )),
    }
}

/// 只用 ring 作为 TLS 加密实现（纯 Rust 加少量汇编，三个平台的 CI 都不需要 cmake / NASM）；
/// 进程内只装一次，已装过时忽略。rustls 0.23.48 起把它标为弃用，理由是 ring 不支持后量子密钥交换；
/// 对游戏接口这点可以接受，换回 aws-lc-rs 只需改 Cargo 特性和这里。
#[allow(deprecated)]
pub fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn opt(name: &'static str, value: Option<i64>) -> Vec<(&'static str, i64)> {
    value.map(|v| (name, v)).into_iter().collect()
}

fn api_error(status: StatusCode, json: Option<Value>) -> ClientError {
    let field = |k: &str| {
        json.as_ref()
            .and_then(|j| j.get(k))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    match field("code") {
        Some(code) => ClientError::Api {
            status: status.as_u16(),
            code,
            message: field("message").unwrap_or_default(),
            index: json
                .as_ref()
                .and_then(|j| j.get("index"))
                .and_then(Value::as_u64),
        },
        None => ClientError::Api {
            status: status.as_u16(),
            code: format!("HTTP_{}", status.as_u16()),
            message: status.canonical_reason().unwrap_or("请求失败").to_owned(),
            index: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_only_for_loopback() {
        for ok in [
            "http://127.0.0.1:8080/",
            "http://localhost:8080",
            "http://[::1]:8080",
            "https://town.example",
            "https://10.0.0.2:8443",
        ] {
            assert!(check_server(ok).is_ok(), "{ok}");
        }
        assert_eq!(
            check_server("http://127.0.0.1:8080/").unwrap(),
            "http://127.0.0.1:8080"
        );
        for bad in [
            "http://town.example",
            "http://10.0.0.2:8080",
            "http://localhost.evil.example",
            "ftp://127.0.0.1",
            "127.0.0.1:8080",
            "https://",
        ] {
            assert!(check_server(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn new_rejects_cleartext_remote_without_panicking() {
        let token: Arc<dyn TokenSource> = Arc::new(crate::token::StaticToken::new("tt_x"));
        let err = TownClient::new("http://town.example", token.clone())
            .err()
            .expect("应拒绝");
        assert_eq!(err.code(), "INVALID_SERVER");
        assert!(TownClient::new("http://127.0.0.1:8080", token).is_ok());
    }
}
