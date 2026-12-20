//! 说明文件（`<id>.toml`）：只记署名、许可与标题，不携带任何数值规则。

use serde::Deserialize;

use crate::{AssetKind, Finding};

const MAX_TITLE_CHARS: usize = 12;
const MAX_AUTHOR_LEN: usize = 39;
const MAX_MODEL_CHARS: usize = 100;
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

/// Unicode 格式字符（类别 Cf）：零宽字符、双向文字控制、BOM 等，看不见却能改变显示。
fn is_format_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// 文本字段不得含控制字符（含换行）或不可见的格式字符。
fn check_visible(field: &str, value: &str, bad: &mut Vec<Finding>) {
    if value.chars().any(|c| c.is_control() || is_format_char(c)) {
        bad.push(fail(format!(
            "{field} 含控制字符或不可见的格式字符（换行、零宽字符、双向文字控制等），请删掉"
        )));
    }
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
    check_visible("title_zh", &meta.title_zh, &mut bad);
    check_visible("title_en", &meta.title_en, &mut bad);
    check_visible("model", &meta.model, &mut bad);
    if !valid_author(&meta.author) {
        bad.push(fail(
            "author 必须是 GitHub 用户名（字母、数字、连字符，1–39 个字符）",
        ));
    }
    if meta.model.trim().is_empty() {
        bad.push(fail("model 不能为空，请写明用哪个模型/工具生成"));
    } else if meta.model.chars().count() > MAX_MODEL_CHARS {
        bad.push(fail(format!(
            "model 最多 {MAX_MODEL_CHARS} 个字符，实际 {} 个",
            meta.model.chars().count()
        )));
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
