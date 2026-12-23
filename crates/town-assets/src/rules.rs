//! 图片规则：文件大小、解码、画布、alpha、四角、调色板、覆盖率、锚点。

use std::io::Cursor;

use serde_json::{Value, json};

use crate::{AssetKind, PALETTE};

/// 文件大小上限。
const MAX_FILE_BYTES: usize = 16 * 1024;
/// 解码前允许声称的最大边长（远大于合法画布，仅用来挡住解压炸弹）。
const MAX_DECODE_SIDE: u32 = 64;
/// 单条规则最多列出的明细条数。
const MAX_DETAILS: usize = 10;
const MIN_OPAQUE_ICON: usize = 40;
const MIN_OPAQUE_DECOR: usize = 120;
const ANCHOR_MIN: u8 = 33;
const ANCHOR_MAX: u8 = 41;

/// 一条规则的检查结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// 稳定的规则名。
    pub rule: &'static str,
    pub ok: bool,
    pub message: String,
    /// 最多 10 条违规明细。
    pub details: Vec<String>,
    /// 违规总数（通过时为 0）。
    pub total: usize,
}

impl Finding {
    pub(crate) fn pass(rule: &'static str, message: impl Into<String>) -> Self {
        Finding {
            rule,
            ok: true,
            message: message.into(),
            details: Vec::new(),
            total: 0,
        }
    }

    pub(crate) fn fail(rule: &'static str, message: impl Into<String>) -> Self {
        Finding {
            rule,
            ok: false,
            message: message.into(),
            details: Vec::new(),
            total: 1,
        }
    }

    /// 带明细的失败：`all` 是全部违规描述，只保留前 10 条。
    pub(crate) fn fail_with(
        rule: &'static str,
        message: impl Into<String>,
        all: Vec<String>,
    ) -> Self {
        let total = all.len();
        let details = all.into_iter().take(MAX_DETAILS).collect();
        Finding {
            rule,
            ok: false,
            message: message.into(),
            details,
            total,
        }
    }
}

/// 全部规则的校验报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub kind: AssetKind,
    pub findings: Vec<Finding>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.findings.iter().all(|f| f.ok)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "passed": self.passed(),
            "findings": findings_json(&self.findings),
        })
    }
}

/// 报告 JSON 里的 `findings` 数组。
pub(crate) fn findings_json(findings: &[Finding]) -> Value {
    findings
        .iter()
        .map(|f| {
            json!({
                "rule": f.rule,
                "ok": f.ok,
                "message": f.message,
                "details": f.details,
                "total": f.total,
            })
        })
        .collect()
}

/// 解码后的 8 位 RGBA 图像。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    pub(crate) fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    fn pixels(&self) -> impl Iterator<Item = (u32, u32, [u8; 4])> + '_ {
        (0..self.height).flat_map(move |y| (0..self.width).map(move |x| (x, y, self.pixel(x, y))))
    }
}

/// 解码 PNG：先读 IHDR 拒绝过大尺寸，只接受 8 位 RGBA、非动画。
pub fn decode(png_bytes: &[u8]) -> Result<Image, String> {
    decode_within(png_bytes, (MAX_DECODE_SIDE, MAX_DECODE_SIDE), 64 * 64 * 8)
}

/// 同 [`decode`]，声称尺寸的上限（宽, 高）与解码缓冲上限由调用方给出。
pub(crate) fn decode_within(
    png_bytes: &[u8],
    (max_width, max_height): (u32, u32),
    max_bytes: usize,
) -> Result<Image, String> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    // 解码缓冲不会超过合法尺寸所需的量。
    decoder.set_limits(png::Limits { bytes: max_bytes });
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("不是有效的 PNG 文件（{e}）"))?;
    let info = reader.info();
    if info.width > max_width || info.height > max_height {
        return Err(format!(
            "图片尺寸 {} × {} 远超允许范围，已拒绝解码",
            info.width, info.height
        ));
    }
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "必须是 8 位 RGBA 的 PNG，实际为 {:?}、{:?}",
            info.color_type, info.bit_depth
        ));
    }
    if info.animation_control.is_some() {
        return Err("不支持动画 PNG（APNG）".to_string());
    }
    let (width, height) = (info.width, info.height);
    let mut rgba = vec![0u8; reader.output_buffer_size().ok_or("图片尺寸异常")?];
    let frame = reader
        .next_frame(&mut rgba)
        .map_err(|e| format!("PNG 数据损坏或被截断（{e}）"))?;
    rgba.truncate(frame.buffer_size());
    Ok(Image {
        width,
        height,
        rgba,
    })
}

/// 校验一张贡献素材。`decode` 或 `canvas` 失败后，后续规则不再运行。
pub fn validate(kind: AssetKind, png_bytes: &[u8], anchor_y: Option<u8>) -> Report {
    let mut findings = Vec::new();
    let report = |findings| Report { kind, findings };

    if png_bytes.len() > MAX_FILE_BYTES {
        findings.push(Finding::fail(
            "file_size",
            format!(
                "文件 {} 字节，超过上限 16 KiB（{} 字节）",
                png_bytes.len(),
                MAX_FILE_BYTES
            ),
        ));
        return report(findings);
    }
    findings.push(Finding::pass(
        "file_size",
        format!("文件 {} 字节，未超过 16 KiB", png_bytes.len()),
    ));

    let image = match decode(png_bytes) {
        Ok(image) => {
            findings.push(Finding::pass("decode", "PNG 可解码，8 位 RGBA、非动画"));
            image
        }
        Err(msg) => {
            findings.push(Finding::fail("decode", msg));
            return report(findings);
        }
    };

    let (w, h) = kind.size();
    if (image.width, image.height) != (w, h) {
        findings.push(Finding::fail(
            "canvas",
            format!(
                "画布必须是 {w} × {h}，实际是 {} × {}",
                image.width, image.height
            ),
        ));
        return report(findings);
    }
    findings.push(Finding::pass("canvas", format!("画布 {w} × {h}")));

    findings.push(check_alpha(&image));
    findings.push(check_corners(&image));
    findings.push(check_palette(&image));
    findings.push(check_coverage(kind, &image));
    if kind == AssetKind::Decor {
        findings.push(check_anchor(&image, anchor_y));
    }
    report(findings)
}

pub(crate) fn check_alpha(image: &Image) -> Finding {
    let bad: Vec<String> = image
        .pixels()
        .filter(|(_, _, p)| p[3] != 0 && p[3] != 255)
        .map(|(x, y, p)| format!("({x}, {y}) alpha = {}", p[3]))
        .collect();
    if bad.is_empty() {
        Finding::pass("alpha", "alpha 只有 0 和 255")
    } else {
        let msg = format!("有 {} 个像素是半透明，alpha 只能是 0 或 255", bad.len());
        Finding::fail_with("alpha", msg, bad)
    }
}

fn check_corners(image: &Image) -> Finding {
    let (w, h) = (image.width - 1, image.height - 1);
    let bad: Vec<String> = [(0, 0), (w, 0), (0, h), (w, h)]
        .into_iter()
        .filter(|&(x, y)| image.pixel(x, y)[3] != 0)
        .map(|(x, y)| format!("({x}, {y}) 不透明"))
        .collect();
    if bad.is_empty() {
        Finding::pass("corners", "四角透明")
    } else {
        let msg = format!("四个角必须全透明，有 {} 个角不透明", bad.len());
        Finding::fail_with("corners", msg, bad)
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn nearest(c: [u8; 3]) -> [u8; 3] {
    let dist = |p: &[u8; 3]| -> i32 {
        (0..3)
            .map(|i| (i32::from(p[i]) - i32::from(c[i])).pow(2))
            .sum()
    };
    *PALETTE.iter().min_by_key(|p| dist(p)).expect("调色板非空")
}

pub(crate) fn check_palette(image: &Image) -> Finding {
    let bad: Vec<String> = image
        .pixels()
        .filter(|(_, _, p)| p[3] == 255)
        .filter_map(|(x, y, p)| {
            let c = [p[0], p[1], p[2]];
            (!PALETTE.contains(&c)).then(|| {
                format!(
                    "({x}, {y}) {} 不在调色板内，最接近 {}",
                    hex(c),
                    hex(nearest(c))
                )
            })
        })
        .collect();
    if bad.is_empty() {
        Finding::pass("palette", "不透明像素全部取自 16 色调色板")
    } else {
        let msg = format!("有 {} 个像素不在 16 色调色板内", bad.len());
        Finding::fail_with("palette", msg, bad)
    }
}

fn opaque_count(image: &Image) -> usize {
    image.pixels().filter(|(_, _, p)| p[3] == 255).count()
}

fn check_coverage(kind: AssetKind, image: &Image) -> Finding {
    let min = match kind {
        AssetKind::Icon => MIN_OPAQUE_ICON,
        AssetKind::Decor => MIN_OPAQUE_DECOR,
    };
    let n = opaque_count(image);
    if n >= min {
        Finding::pass("coverage", format!("不透明像素 {n} 个，不少于 {min}"))
    } else {
        Finding {
            rule: "coverage",
            ok: false,
            message: format!("不透明像素只有 {n} 个，至少需要 {min} 个"),
            details: Vec::new(),
            total: n,
        }
    }
}

fn check_anchor(image: &Image, anchor_y: Option<u8>) -> Finding {
    let Some(a) = anchor_y else {
        return Finding::fail(
            "anchor",
            format!("装饰必须提供 anchor_y（{ANCHOR_MIN}–{ANCHOR_MAX}）"),
        );
    };
    if !(ANCHOR_MIN..=ANCHOR_MAX).contains(&a) {
        return Finding::fail(
            "anchor",
            format!("anchor_y = {a}，必须在 {ANCHOR_MIN}–{ANCHOR_MAX} 之间"),
        );
    }
    let lowest = image
        .pixels()
        .filter(|(_, _, p)| p[3] == 255)
        .map(|(_, y, _)| y)
        .max();
    let Some(lowest) = lowest else {
        return Finding::fail("anchor", "图片没有不透明像素，无法确定最低一行");
    };
    let (lo, hi) = (u32::from(a), u32::from(a) + 8);
    if (lo..=hi).contains(&lowest) {
        Finding::pass(
            "anchor",
            format!("anchor_y = {a}，最低不透明行 y = {lowest}"),
        )
    } else {
        Finding::fail(
            "anchor",
            format!(
                "最低不透明行 y = {lowest}，必须落在 anchor_y 到 anchor_y + 8（{lo}–{hi}）之间"
            ),
        )
    }
}
