//! AI 凭据从哪里来。程序只从系统钥匙串读令牌（服务名 `token-town`，账户为服务器地址），
//! 不读环境变量、不写文件；测试用 [`StaticToken`]，绝不碰真实钥匙串。
//!
//! 令牌是秘密：本模块的错误与 Debug 输出都不包含令牌本身。

pub use town_tools::token::{StaticToken, TokenError, TokenSource, normalize_server};

/// 钥匙串条目的服务名。
pub const KEYRING_SERVICE: &str = "token-town";

/// 系统钥匙串里某个服务器的凭据（macOS 钥匙串、Windows 凭据管理器、Linux Secret Service）。
#[derive(Debug, Clone)]
pub struct KeyringToken {
    server: String,
}

impl KeyringToken {
    /// `server` 应是 [`normalize_server`] 处理过的地址，作为钥匙串账户名。
    pub fn new(server: impl Into<String>) -> Self {
        KeyringToken {
            server: server.into(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry, TokenError> {
        keyring::Entry::new(KEYRING_SERVICE, &self.server).map_err(store_error)
    }

    /// 保存（覆盖）令牌。
    pub fn store(&self, token: &str) -> Result<(), TokenError> {
        self.entry()?.set_password(token).map_err(store_error)
    }

    /// 删除令牌；返回删除前是否存在。
    pub fn delete(&self) -> Result<bool, TokenError> {
        match self.entry()?.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(e) => Err(store_error(e)),
        }
    }
}

impl TokenSource for KeyringToken {
    fn token(&self) -> Result<String, TokenError> {
        match self.entry()?.get_password() {
            Ok(t) => Ok(t),
            Err(keyring::Error::NoEntry) => Err(TokenError::Missing),
            Err(e) => Err(store_error(e)),
        }
    }
}

/// 钥匙串错误只保留描述，不会含令牌（令牌从不放进错误里）。
fn store_error(e: keyring::Error) -> TokenError {
    TokenError::Store(e.to_string())
}

/// 从粘贴内容里取出令牌。终端可能给粘贴内容包上「括号粘贴」控制符（`ESC[200~` … `ESC[201~`），
/// 也可能带上换行或空白：找到第一个 `tt_` 加 64 位十六进制就只取这一段；找不到就原样去掉首尾空白，
/// 交给 [`looks_like_token`] 报格式错误。
pub fn extract_token(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut from = 0;
    while let Some(pos) = raw[from..].find("tt_") {
        let start = from + pos;
        let hex = &bytes[start + 3..];
        if hex.len() >= 64 && hex[..64].iter().all(u8::is_ascii_hexdigit) {
            return raw[start..start + 67].to_owned();
        }
        from = start + 3;
    }
    raw.trim().to_owned()
}

/// 粗查令牌格式：`tt_` 加 64 位十六进制。只用来尽早提示粘贴错了，真正的校验在服务器。
pub fn looks_like_token(token: &str) -> bool {
    token
        .strip_prefix("tt_")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_shape() {
        assert!(looks_like_token(&format!("tt_{}", "a1".repeat(32))));
        assert!(!looks_like_token("tt_short"));
        assert!(!looks_like_token(&format!("xx_{}", "a1".repeat(32))));
    }

    #[test]
    fn extracts_token_from_pasted_text() {
        let tok = format!("tt_{}", "a1".repeat(32));
        // 括号粘贴控制符、换行、空白、重复粘贴都只取第一个完整令牌
        assert_eq!(extract_token(&format!("\x1b[200~{tok}\x1b[201~")), tok);
        assert_eq!(extract_token(&format!("  {tok}\r\n")), tok);
        assert_eq!(extract_token(&format!("{tok}{tok}")), tok);
        assert_eq!(extract_token(&format!("tt_x {tok}")), tok);
        // 找不到完整令牌就原样去空白，交给格式检查报错
        assert_eq!(extract_token("  tt_short \n"), "tt_short");
        assert!(!looks_like_token(&extract_token("tt_short")));
    }
}
