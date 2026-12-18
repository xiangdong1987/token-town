//! 留言与手记的文本规则。

use crate::RuleError;
use crate::island::clean_text;

/// 签名簿留言最大字符数。
pub const MESSAGE_MAX_CHARS: usize = 120;
/// 手记最大字符数。
pub const NOTE_MAX_CHARS: usize = 280;

/// 清理并校验留言：去首尾空白，1–120 字，不含控制字符。
pub fn clean_message(text: &str) -> Result<String, RuleError> {
    clean_text(text, MESSAGE_MAX_CHARS, false, "message")
}

/// 清理并校验手记：去首尾空白，1–280 字，不含控制字符。
pub fn clean_note(text: &str) -> Result<String, RuleError> {
    clean_text(text, NOTE_MAX_CHARS, false, "note")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_limits() {
        assert_eq!(clean_message("  你好  ").unwrap(), "你好");
        assert!(clean_message(&"字".repeat(120)).is_ok());
        assert_eq!(
            clean_message(&"字".repeat(121)),
            Err(RuleError::InvalidText("message"))
        );
        assert!(clean_message("   ").is_err());
        assert!(clean_message("a\nb").is_err());
        assert!(clean_message("a\u{7}b").is_err());
    }

    #[test]
    fn note_limits() {
        assert!(clean_note(&"字".repeat(280)).is_ok());
        assert_eq!(
            clean_note(&"字".repeat(281)),
            Err(RuleError::InvalidText("note"))
        );
        assert!(clean_note("").is_err());
    }
}
