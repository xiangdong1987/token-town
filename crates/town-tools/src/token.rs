//! 令牌来源的抽象：工具与客户端只依赖 [`TokenSource`]，不关心令牌存在哪。
//!
//! 令牌是秘密：本模块的错误与 Debug 输出都不包含令牌本身。

use std::fmt;

/// 取令牌失败。
#[derive(Debug)]
pub enum TokenError {
    /// 钥匙串里没有这个服务器的凭据。
    Missing,
    /// 远程 MCP 请求没带可用的 `Authorization: Bearer` 头。
    MissingBearer,
    /// 钥匙串不可用或读写失败。
    Store(String),
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenError::Missing => {
                write!(
                    f,
                    "还没有登录：请先在网页「连接 AI」面板创建凭据，再运行 `town-mcp login`"
                )
            }
            TokenError::MissingBearer => {
                write!(f, "缺少 AI 凭据：请在 AI 客户端里重新授权 Token Town")
            }
            TokenError::Store(e) => write!(f, "系统钥匙串不可用：{e}"),
        }
    }
}

impl std::error::Error for TokenError {}

/// 提供 Bearer 令牌。每次请求都重新取，`town-mcp logout` 后立即生效。
pub trait TokenSource: Send + Sync {
    fn token(&self) -> Result<String, TokenError>;
}

/// 固定令牌（测试与 `login` 校验用）。
pub struct StaticToken(String);

impl StaticToken {
    pub fn new(token: impl Into<String>) -> Self {
        StaticToken(token.into())
    }
}

impl fmt::Debug for StaticToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StaticToken(<redacted>)")
    }
}

impl TokenSource for StaticToken {
    fn token(&self) -> Result<String, TokenError> {
        Ok(self.0.clone())
    }
}

/// 统一服务器地址写法（去掉首尾空白与末尾的 `/`），钥匙串账户名因此稳定。
pub fn normalize_server(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_token_debug_is_redacted() {
        let t = StaticToken::new("tt_secret");
        assert_eq!(t.token().unwrap(), "tt_secret");
        assert!(!format!("{t:?}").contains("secret"));
    }

    #[test]
    fn normalizes_server_url() {
        assert_eq!(
            normalize_server(" http://127.0.0.1:8080/ "),
            "http://127.0.0.1:8080"
        );
    }
}
