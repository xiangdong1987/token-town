//! 岛上作品（docs/island-artifacts.md §5）的本地预检与内容脱敏。
//!
//! 预检只按联调契约挡住明显不合格的提交（标题、简介长度，content 上限，伪 PNG、超尺寸 PNG，
//! 误把路径或 URL 当内容），省一次上传并给 AI 清楚的提示；权威校验仍在 town-server。
//! 工具返回与错误信息一律不回显作品内容。

use serde_json::{Map, Value};

/// 标题 1–40 字。
pub const TITLE_MAX_CHARS: usize = 40;
/// 简介 0–160 字。
pub const DESCRIPTION_MAX_CHARS: usize = 160;
/// 单份内容上限 64 KiB（PNG 按解码后字节，其他按 UTF-8 字节）。
pub const CONTENT_MAX_BYTES: usize = 64 * 1024;
/// PNG 宽高上限。
pub const PNG_MAX_SIDE: u32 = 512;

/// 作品格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Markdown,
    Html,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Markdown => "markdown",
            Format::Html => "html",
        }
    }

    pub fn parse(s: &str) -> Option<Format> {
        match s {
            "png" => Some(Format::Png),
            "markdown" => Some(Format::Markdown),
            "html" => Some(Format::Html),
            _ => None,
        }
    }
}

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const PNG_IEND: [u8; 12] = [0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82];

/// 按契约预检一份作品，通过时返回内容字节数（PNG 为解码后字节）。
/// 错误信息只描述问题，不含内容本身。
pub fn check(
    title: &str,
    description: &str,
    format: Format,
    content: &str,
) -> Result<usize, String> {
    let title_len = title.chars().count();
    if title.trim().is_empty() || title_len > TITLE_MAX_CHARS {
        return Err(format!(
            "标题需为 1–{TITLE_MAX_CHARS} 字（当前 {title_len} 字）"
        ));
    }
    let desc_len = description.chars().count();
    if desc_len > DESCRIPTION_MAX_CHARS {
        return Err(format!(
            "简介最多 {DESCRIPTION_MAX_CHARS} 字（当前 {desc_len} 字）"
        ));
    }
    match format {
        Format::Png => {
            if content.trim_start().starts_with("data:") {
                return Err("PNG 的 content 需是纯 base64，不要带 data: 前缀".into());
            }
            let bytes = decode_base64(content)
                .ok_or("PNG 的 content 需是纯 base64（标准字母表，不含空白与换行）")?;
            if bytes.len() > CONTENT_MAX_BYTES {
                return Err(format!(
                    "文件过大：{} 字节，上限 {CONTENT_MAX_BYTES} 字节",
                    bytes.len()
                ));
            }
            let (w, h) = png_size(&bytes).ok_or("content 不是有效的 PNG 文件")?;
            if w > PNG_MAX_SIDE || h > PNG_MAX_SIDE {
                return Err(format!(
                    "PNG 尺寸 {w}×{h} 超过上限 {PNG_MAX_SIDE}×{PNG_MAX_SIDE}"
                ));
            }
            Ok(bytes.len())
        }
        Format::Markdown | Format::Html => {
            if content.len() > CONTENT_MAX_BYTES {
                return Err(format!(
                    "文件过大：{} 字节，上限 {CONTENT_MAX_BYTES} 字节",
                    content.len()
                ));
            }
            if looks_like_reference(content) {
                return Err(
                    "content 需是文件内容本身，不接受本机路径或网址；请读出选定文件的全文再提交"
                        .into(),
                );
            }
            Ok(content.len())
        }
    }
}

/// 内容字节数：PNG 能解码时为解码后字节，否则为字符串的 UTF-8 字节。
pub fn content_bytes(format: Option<&str>, content: &str) -> usize {
    match format.and_then(Format::parse) {
        Some(Format::Png) => decode_base64(content).map_or(content.len(), |b| b.len()),
        _ => content.len(),
    }
}

/// 单行、无空白、以路径或 URL 开头：多半是把路径 / 链接当成了内容。
fn looks_like_reference(content: &str) -> bool {
    let s = content.trim();
    if s.is_empty() || s.len() > 1024 || s.contains(char::is_whitespace) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    let windows_drive = {
        let b = s.as_bytes();
        b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/')
    };
    [
        "/", "~/", "./", "../", "file:", "http://", "https://", "\\\\",
    ]
    .iter()
    .any(|p| lower.starts_with(p))
        || windows_drive
}

/// 与服务端一致，只接收有标准填充的纯 base64。
pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    if s.is_empty() {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

/// PNG 结构的最低检查：签名、首块为 13 字节 IHDR、宽高非零、以 IEND 结尾。返回（宽, 高）。
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 8 + 8 + 13 + 4 + PNG_IEND.len() || bytes[..8] != PNG_SIGNATURE {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    if be(8) != 13 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let (w, h) = (be(16), be(20));
    if w == 0 || h == 0 || !bytes.ends_with(&PNG_IEND) {
        return None;
    }
    Some((w, h))
}

/// 去掉所有字符串型的 `content` 字段，并在所在对象上标 `contentOmitted: true`。
/// 用于提案与展位的工具返回：作品正文不回显给 AI。
pub fn omit_content(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            let mut omitted = false;
            for (k, v) in map {
                if k == "content" && v.is_string() {
                    omitted = true;
                    continue;
                }
                out.insert(k, omit_content(v));
            }
            if omitted {
                out.insert("contentOmitted".into(), Value::Bool(true));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(omit_content).collect()),
        other => other,
    }
}

/// 兜底：把任何等于已提交内容的字符串替换成占位符（防服务器在别的字段里回显）。
pub fn scrub_exact(value: Value, needle: &str) -> Value {
    if needle.is_empty() {
        return value;
    }
    match value {
        Value::String(s) if s == needle => Value::String(OMITTED.into()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, scrub_exact(v, needle)))
                .collect(),
        ),
        Value::Array(items) => {
            Value::Array(items.into_iter().map(|v| scrub_exact(v, needle)).collect())
        }
        other => other,
    }
}

/// 替换回显内容的占位符。
pub const OMITTED: &str = "（作品内容已省略）";

/// 展位读取结果给 AI 的形态：`{revision, artifact}`，artifact 去掉正文、补上 `bytes`。
pub fn summarize_slot(mut data: Value) -> Value {
    if let Some(obj) = data.get_mut("artifact").and_then(Value::as_object_mut)
        && let Some(Value::String(content)) = obj.get("content")
    {
        let bytes = content_bytes(obj.get("format").and_then(Value::as_str), content);
        obj.insert("bytes".into(), Value::from(bytes));
    }
    omit_content(data)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// 标准 base64 编码（测试造数据用）。
    pub(crate) fn encode_base64(bytes: &[u8]) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// 结构上合格的最小 PNG 外壳（签名 + IHDR + IEND；CRC 不校验）。
    pub(crate) fn fake_png(w: u32, h: u32) -> Vec<u8> {
        let mut v = PNG_SIGNATURE.to_vec();
        v.extend_from_slice(&13u32.to_be_bytes());
        v.extend_from_slice(b"IHDR");
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&[8, 6, 0, 0, 0]);
        v.extend_from_slice(&[0, 0, 0, 0]);
        v.extend_from_slice(&PNG_IEND);
        v
    }

    #[test]
    fn base64_roundtrip_and_strictness() {
        for len in 0..10 {
            let data: Vec<u8> = (0..len as u8).map(|i| i.wrapping_mul(37)).collect();
            let enc = encode_base64(&data);
            if len == 0 {
                assert_eq!(decode_base64(&enc), None);
                continue;
            }
            assert_eq!(decode_base64(&enc).as_deref(), Some(&data[..]), "{enc}");
            let unpadded = enc.trim_end_matches('=');
            if unpadded != enc {
                assert!(decode_base64(unpadded).is_none());
            }
        }
        assert_eq!(decode_base64("aGVsbG8="), Some(b"hello".to_vec()));
        for bad in [
            "aGVs bG8=",
            "aGVs\nbG8=",
            "a",
            "aGVsbG8===",
            "aG=sbG8=",
            "aGVsbG8-",
            "=",
            "aGVsbG8==",
        ] {
            assert_eq!(decode_base64(bad), None, "{bad}");
        }
    }

    #[test]
    fn png_checks() {
        let ok = encode_base64(&fake_png(32, 32));
        assert_eq!(
            check("潮汐", "", Format::Png, &ok),
            Ok(fake_png(32, 32).len())
        );
        assert!(check("t", "", Format::Png, &encode_base64(&fake_png(512, 512))).is_ok());
        for (w, h) in [(513, 1), (1, 513), (0, 4)] {
            assert!(check("t", "", Format::Png, &encode_base64(&fake_png(w, h))).is_err());
        }
        // 伪装：GIF 头、截断、文本、data: 前缀、带换行。
        assert!(
            check(
                "t",
                "",
                Format::Png,
                &encode_base64(b"GIF89a\x01\x00\x01\x00")
            )
            .is_err()
        );
        let truncated = fake_png(8, 8);
        let truncated = encode_base64(&truncated[..truncated.len() - 1]);
        assert!(check("t", "", Format::Png, &truncated).is_err());
        assert!(check("t", "", Format::Png, "<svg/>").is_err());
        let err = check("t", "", Format::Png, &format!("data:image/png;base64,{ok}")).unwrap_err();
        assert!(err.contains("data:"), "{err}");
        let wrapped = format!("{}\n{}", &ok[..8], &ok[8..]);
        assert!(check("t", "", Format::Png, &wrapped).is_err());
        // 解码后超过 64 KiB。
        let mut big = fake_png(16, 16);
        big.splice(33..33, std::iter::repeat_n(0u8, CONTENT_MAX_BYTES));
        assert!(
            check("t", "", Format::Png, &encode_base64(&big))
                .unwrap_err()
                .contains("过大")
        );
    }

    #[test]
    fn text_limits() {
        assert!(check("", "", Format::Markdown, "# hi").is_err());
        assert!(check("   ", "", Format::Markdown, "# hi").is_err());
        assert!(
            check(
                &"字".repeat(40),
                &"简".repeat(160),
                Format::Markdown,
                "# hi"
            )
            .is_ok()
        );
        assert!(check(&"字".repeat(41), "", Format::Markdown, "# hi").is_err());
        assert!(check("t", &"简".repeat(161), Format::Markdown, "# hi").is_err());
        assert!(check("t", "", Format::Html, &"a".repeat(CONTENT_MAX_BYTES)).is_ok());
        assert!(check("t", "", Format::Html, &"a".repeat(CONTENT_MAX_BYTES + 1)).is_err());
        // 多字节按 UTF-8 字节算。
        assert!(
            check(
                "t",
                "",
                Format::Markdown,
                &"字".repeat(CONTENT_MAX_BYTES / 3 + 1)
            )
            .is_err()
        );
        // 路径与网址不是内容。
        for r in [
            "/Users/a/game.html",
            "~/notes.md",
            "./a.md",
            "C:\\work\\a.html",
            "file:///tmp/a.html",
            "https://example.com/a.html",
        ] {
            assert!(check("t", "", Format::Html, r).is_err(), "{r}");
        }
        assert!(check("t", "", Format::Markdown, "/ 开头的一句话").is_ok());
        assert!(check("t", "", Format::Html, "<p>https://example.com</p>").is_ok());
        // 错误信息不回显内容。
        let secret = "SECRET_BODY_".repeat(6000);
        let err = check("t", "", Format::Markdown, &secret).unwrap_err();
        assert!(!err.contains("SECRET_BODY_"), "{err}");
    }

    #[test]
    fn omit_and_summarize() {
        let out = omit_content(json!({
            "id": 1, "kind": "artifact",
            "payload": { "title": "t", "format": "markdown", "content": "# 正文" },
            "preview": { "x": 1, "y": 2, "bytes": 8, "previousTitle": null },
            "events": [{ "content": { "text": "留言" } }],
        }));
        assert!(out["payload"].get("content").is_none());
        assert_eq!(out["payload"]["contentOmitted"], true);
        assert_eq!(out["payload"]["title"], "t");
        assert_eq!(out["preview"]["bytes"], 8);
        // 非字符串的 content（岛史里的留言对象）保持不动。
        assert_eq!(out["events"][0]["content"]["text"], "留言");

        let scrubbed = scrub_exact(json!({ "a": ["x", "BODY"], "b": "BODY" }), "BODY");
        assert_eq!(scrubbed, json!({ "a": ["x", OMITTED], "b": OMITTED }));

        let png = encode_base64(&fake_png(4, 4));
        let slot = summarize_slot(json!({
            "revision": 3,
            "artifact": { "title": "t", "description": "", "format": "png", "content": png, "x": 6, "y": 9 },
        }));
        assert_eq!(slot["revision"], 3);
        assert_eq!(slot["artifact"]["bytes"], fake_png(4, 4).len());
        assert_eq!(slot["artifact"]["contentOmitted"], true);
        assert!(slot["artifact"].get("content").is_none());
        assert_eq!(slot["artifact"]["x"], 6);
        let empty = summarize_slot(json!({ "revision": 0, "artifact": null }));
        assert_eq!(empty, json!({ "revision": 0, "artifact": null }));
    }
}
