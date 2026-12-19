//! 说明文件（`<id>.toml`）：只记署名、许可与标题，不携带任何数值规则。

use serde::Deserialize;

use crate::{AssetKind, Finding};

const MAX_TITLE_CHARS: usize = 12;
const MAX_AUTHOR_LEN: usize = 39;
const ANCHOR_MIN: u8 = 33;
const ANCHOR_MAX: u8 = 41;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum License {
    #[serde(rename = "CC0-1.0")]
    Cc0,
    #[serde(rename = "CC-BY-4.0")]
    CcBy4,
}

impl License {
    pub fn as_str(self) -> &'static str {
        match self {
            License::Cc0 => "CC0-1.0",
            License::CcBy4 => "CC-BY-4.0",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub title_zh: String,
    pub title_en: String,
    pub author: String,
    pub license: License,
    pub model: String,
    pub anchor_y: Option<u8>,
    #[serde(default)]
    pub retired: bool,
}

fn fail(msg: impl Into<String>) -> Finding {
    Finding::fail("meta", msg)
}

/// GitHub 用户名字符集：字母、数字、连字符，1–39 个字符。
fn valid_author(a: &str) -> bool {
    (1..=MAX_AUTHOR_LEN).contains(&a.len())
        && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn check_title(field: &str, value: &str, bad: &mut Vec<Finding>) {
    let n = value.trim().chars().count();
    if n == 0 || value.chars().count() > MAX_TITLE_CHARS {
        bad.push(fail(format!(
            "{field} 必须是 1–{MAX_TITLE_CHARS} 个字，实际 {} 个字",
            value.chars().count()
        )));
    }
}

/// 解析并检查说明文件；所有违规一次列全。
pub fn parse_meta(kind: AssetKind, toml: &str) -> Result<Meta, Vec<Finding>> {
    let meta: Meta = toml::from_str(toml)
        .map_err(|e| vec![fail(format!("说明文件无法解析：{}", e.message().trim()))])?;

    let mut bad = Vec::new();
    check_title("title_zh", &meta.title_zh, &mut bad);
    check_title("title_en", &meta.title_en, &mut bad);
    if !valid_author(&meta.author) {
        bad.push(fail(
            "author 必须是 GitHub 用户名（字母、数字、连字符，1–39 个字符）",
        ));
    }
    if meta.model.trim().is_empty() {
        bad.push(fail("model 不能为空，请写明用哪个模型/工具生成"));
    }
    match (kind, meta.anchor_y) {
        (AssetKind::Icon, Some(_)) => bad.push(fail("图标的说明文件不能有 anchor_y")),
        (AssetKind::Decor, None) => bad.push(fail(format!(
            "装饰的说明文件必须有 anchor_y（{ANCHOR_MIN}–{ANCHOR_MAX}）"
        ))),
        (AssetKind::Decor, Some(a)) if !(ANCHOR_MIN..=ANCHOR_MAX).contains(&a) => {
            bad.push(fail(format!(
                "anchor_y = {a}，必须在 {ANCHOR_MIN}–{ANCHOR_MAX} 之间"
            )));
        }
        _ => {}
    }
    if bad.is_empty() { Ok(meta) } else { Err(bad) }
}
