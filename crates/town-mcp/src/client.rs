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
}

impl ClientError {
    /// 稳定的错误码：服务器错误用服务器的 code。
    pub fn code(&self) -> &str {
        match self {
            ClientError::Token(TokenError::Missing) => "NOT_LOGGED_IN",
            ClientError::Token(TokenError::Store(_)) => "KEYCHAIN_UNAVAILABLE",
            ClientError::Api { code, .. } => code,
            ClientError::Transport(_) => "SERVER_UNREACHABLE",
        }
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::Token(e) => write!(f, "{e}"),
            ClientError::Api { code, message, .. } => write!(f, "{code}：{message}"),
            ClientError::Transport(e) => write!(f, "无法访问游戏服务器：{e}"),
        }
    }
}

impl std::error::Error for ClientError {}

pub type ClientResult<T> = Result<T, ClientError>;

/// 一个游戏服务器的客户端。
pub struct TownClient {
    http: reqwest::Client,
    base: String,
    token: Arc<dyn TokenSource>,
}

impl TownClient {
    pub fn new(server: &str, token: Arc<dyn TokenSource>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            // 不跟随重定向：Bearer 令牌只发给配置的服务器。
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("town-mcp/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP 客户端配置固定，构建不会失败");
        TownClient {
            http,
            base: normalize_server(server),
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

    /// `GET /proposals/{id}`：查看自己的提案。
    pub async fn proposal(&self, id: i64) -> ClientResult<Value> {
        self.get(&format!("/proposals/{id}"), &[]).await
    }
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
