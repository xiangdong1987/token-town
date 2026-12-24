//! 奇观图集的校验与重新编码。
//!
//! 图集是所有块从左到右排成一行的 PNG；`cells` 说明哪一格用哪一块。
//! 这里只看图片和格子清单，不看岛：格子能不能建由服务器上的规则判断。

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::Finding;
use crate::rules::{Image, check_alpha, check_palette, decode_within, findings_json};

/// 一个占用的格子：列, 行, 块号。
pub type Cell = (u8, u8, u8); // 列, 行, 块号

/// 每块的宽度。
pub const WONDER_PIECE_W: u32 = 32;
/// 允许的块高度。
pub const WONDER_HEIGHTS: [u32; 4] = [48, 64, 80, 96];
/// 一件奇观最多的块数。
pub const WONDER_MAX_PIECES: u32 = 24;
/// 一件奇观最多占的格数。
pub const WONDER_MAX_CELLS: usize = 128;
/// 图集文件大小上限。
pub const WONDER_MAX_FILE_BYTES: usize = 64 * 1024;

/// 解码前允许声称的最大宽和高。
const MAX_ATLAS_W: u32 = WONDER_PIECE_W * WONDER_MAX_PIECES;
const MAX_ATLAS_H: u32 = WONDER_HEIGHTS[WONDER_HEIGHTS.len() - 1];
/// 岛的边长（格）。
pub(crate) const GRID: u8 = 32;
const MIN_OPAQUE_PIECE: usize = 8;

/// 奇观图集的校验报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WonderReport {
    pub findings: Vec<Finding>,
}

impl WonderReport {
    pub fn passed(&self) -> bool {
        self.findings.iter().all(|f| f.ok)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "kind": "wonder",
            "passed": self.passed(),
            "findings": findings_json(&self.findings),
        })
    }
}

/// 解码图集：只接受 8 位 RGBA、非动画，声称尺寸超过 768 × 96 时拒绝。
pub(crate) fn decode_atlas(png: &[u8]) -> Result<Image, String> {
    let max_bytes = (MAX_ATLAS_W * MAX_ATLAS_H * 4) as usize;
    decode_within(png, (MAX_ATLAS_W, MAX_ATLAS_H), max_bytes)
}

/// 校验一件奇观。`file_size`、`decode` 或 `canvas` 失败后，后续规则不再运行。
pub fn validate_wonder(png: &[u8], pieces: u32, piece_height: u32, cells: &[Cell]) -> WonderReport {
    check(png, pieces, piece_height, cells).0
}

/// 校验通过后返回服务器自己重新编码的 PNG（8 位 RGBA，无任何附加数据块）。
pub fn clean_atlas(
    png: &[u8],
    pieces: u32,
    piece_height: u32,
    cells: &[Cell],
) -> Result<Vec<u8>, WonderReport> {
    let (report, image) = check(png, pieces, piece_height, cells);
    match image {
        Some(image) if report.passed() => Ok(encode(image)),
        _ => Err(report),
    }
}

/// 图片能解码且画布正确时一并返回图像。
fn check(
    png: &[u8],
    pieces: u32,
    piece_height: u32,
    cells: &[Cell],
) -> (WonderReport, Option<Image>) {
    let mut findings = Vec::new();
    let stop = |findings| (WonderReport { findings }, None);

    if png.len() > WONDER_MAX_FILE_BYTES {
        findings.push(Finding::fail(
            "file_size",
            format!(
                "文件 {} 字节，超过上限 64 KiB（{WONDER_MAX_FILE_BYTES} 字节）",
                png.len()
            ),
        ));
        return stop(findings);
    }
    findings.push(Finding::pass(
        "file_size",
        format!("文件 {} 字节，未超过 64 KiB", png.len()),
    ));

    let image = match decode_atlas(png) {
        Ok(image) => {
            findings.push(Finding::pass("decode", "PNG 可解码，8 位 RGBA、非动画"));
            image
        }
        Err(msg) => {
            findings.push(Finding::fail("decode", msg));
            return stop(findings);
        }
    };

    let canvas = check_canvas(&image, pieces, piece_height);
    let canvas_ok = canvas.ok;
    findings.push(canvas);
    if !canvas_ok {
        return stop(findings);
    }

    findings.push(check_alpha(&image));
    findings.push(check_palette(&image));
    findings.push(check_coverage(&image, pieces));
    findings.push(check_corners(&image, pieces));
    findings.push(check_cells(pieces, cells));
    (WonderReport { findings }, Some(image))
}

fn check_canvas(image: &Image, pieces: u32, piece_height: u32) -> Finding {
    if !(1..=WONDER_MAX_PIECES).contains(&pieces) {
        return Finding::fail(
            "canvas",
            format!("pieces = {pieces}，必须在 1–{WONDER_MAX_PIECES} 之间"),
        );
    }
    if !WONDER_HEIGHTS.contains(&piece_height) {
        return Finding::fail(
            "canvas",
            format!("pieceHeight = {piece_height}，只能是 48、64、80 或 96"),
        );
    }
    let width = WONDER_PIECE_W * pieces;
    if (image.width, image.height) != (width, piece_height) {
        return Finding::fail(
            "canvas",
            format!(
                "画布必须是 {width} × {piece_height}，实际是 {} × {}",
                image.width, image.height
            ),
        );
    }
    Finding::pass("canvas", format!("画布 {width} × {piece_height}"))
}

/// 通过时给 `pass`，否则给带明细的失败。
fn finding(rule: &'static str, pass: &str, fail: &str, bad: Vec<String>) -> Finding {
    if bad.is_empty() {
        Finding::pass(rule, pass)
    } else {
        Finding::fail_with(rule, fail, bad)
    }
}

fn check_coverage(image: &Image, pieces: u32) -> Finding {
    let bad = (0..pieces)
        .filter_map(|i| {
            let left = i * WONDER_PIECE_W;
            let n = (0..image.height)
                .flat_map(|y| (left..left + WONDER_PIECE_W).map(move |x| (x, y)))
                .filter(|&(x, y)| image.pixel(x, y)[3] == 255)
                .count();
            (n < MIN_OPAQUE_PIECE).then(|| format!("第 {i} 块只有 {n} 个不透明像素"))
        })
        .collect();
    finding(
        "coverage",
        "每一块的不透明像素都不少于 8 个",
        "每一块至少需要 8 个不透明像素",
        bad,
    )
}

fn check_corners(image: &Image, pieces: u32) -> Finding {
    let bottom = image.height - 1;
    let bad = (0..pieces)
        .flat_map(|i| {
            let left = i * WONDER_PIECE_W;
            [("左下角", left), ("右下角", left + WONDER_PIECE_W - 1)]
                .into_iter()
                .filter(|&(_, x)| image.pixel(x, bottom)[3] != 0)
                .map(move |(corner, x)| format!("第 {i} 块{corner} ({x}, {bottom}) 不透明"))
        })
        .collect();
    finding(
        "corners",
        "每一块的左下角和右下角都透明",
        "每一块的左下角和右下角必须全透明",
        bad,
    )
}

fn check_cells(pieces: u32, cells: &[Cell]) -> Finding {
    if !(1..=WONDER_MAX_CELLS).contains(&cells.len()) {
        return Finding::fail(
            "cells",
            format!("占了 {} 格，必须是 1–{WONDER_MAX_CELLS} 格", cells.len()),
        );
    }
    let mut bad = Vec::new();
    let mut taken = BTreeSet::new();
    let mut used = BTreeSet::new();
    for &(col, row, piece) in cells {
        if col >= GRID || row >= GRID {
            bad.push(format!("格子 ({col}, {row}) 超出 0–{}", GRID - 1));
        }
        if !taken.insert((col, row)) {
            bad.push(format!("格子 ({col}, {row}) 重复"));
        }
        if u32::from(piece) < pieces {
            used.insert(u32::from(piece));
        } else {
            bad.push(format!(
                "格子 ({col}, {row}) 的块号 {piece} 不小于块数 {pieces}"
            ));
        }
    }
    bad.extend(
        (0..pieces)
            .filter(|i| !used.contains(i))
            .map(|i| format!("第 {i} 块没有被任何格子使用")),
    );
    finding(
        "cells",
        "格子清单有效，每一块都被用到",
        "格子清单有问题",
        bad,
    )
}

/// 重新编码。透明像素的颜色清零，看不见的内容不保留。
///
/// 不用行滤波：调色板像素画这样压得最小，即使整张都是噪点也不超过文件上限，
/// 所以结果一定还能通过校验（默认的自适应滤波会把噪点图放大到两倍以上）。
fn encode(mut image: Image) -> Vec<u8> {
    for pixel in image.rgba.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            pixel.fill(0);
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header().expect("写入内存不会失败");
    writer
        .write_image_data(&image.rgba)
        .expect("数据长度与尺寸一致");
    writer.finish().expect("写入内存不会失败");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: [u8; 3] = crate::PALETTE[0];
    const RULES: [&str; 8] = [
        "file_size",
        "decode",
        "canvas",
        "alpha",
        "palette",
        "coverage",
        "corners",
        "cells",
    ];

    fn encode(width: u32, height: u32, rgba: &[u8], text: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        encoder.set_filter(png::Filter::NoFilter);
        if text {
            encoder
                .add_text_chunk("Author".into(), "someone".into())
                .unwrap();
        }
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
        writer.finish().unwrap();
        out
    }

    /// `paint(块号, 块内 x, 块内 y)` 返回该像素的颜色，`None` 为透明。
    fn atlas(pieces: u32, h: u32, paint: impl Fn(u32, u32, u32) -> Option<[u8; 3]>) -> Vec<u8> {
        let width = pieces * WONDER_PIECE_W;
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..width {
                match paint(x / WONDER_PIECE_W, x % WONDER_PIECE_W, y) {
                    Some([r, g, b]) => rgba.extend([r, g, b, 255]),
                    None => rgba.extend([0; 4]),
                }
            }
        }
        encode(width, h, &rgba, false)
    }

    /// 每块中间一个 4 × 4 的实心方块。
    fn block(_piece: u32, x: u32, y: u32) -> Option<[u8; 3]> {
        ((10..14).contains(&x) && (10..14).contains(&y)).then_some(INK)
    }

    fn finding<'a>(report: &'a WonderReport, rule: &str) -> &'a Finding {
        report
            .findings
            .iter()
            .find(|f| f.rule == rule)
            .unwrap_or_else(|| panic!("缺少规则 {rule}：{:?}", report.findings))
    }

    /// 报告停在 `rule`：它是最后一条且失败。
    fn assert_stops_at(report: &WonderReport, rule: &str) {
        let last = report.findings.last().unwrap();
        assert_eq!((last.rule, last.ok), (rule, false), "{:?}", report.findings);
        assert!(!report.passed());
    }

    #[test]
    fn valid_wonder_passes_all_rules() {
        let png = atlas(2, 96, block);
        let report = validate_wonder(&png, 2, 96, &[(3, 10, 0), (4, 10, 1)]);
        assert!(report.passed(), "{:?}", report.findings);
        let rules: Vec<_> = report.findings.iter().map(|f| f.rule).collect();
        assert_eq!(rules, RULES);
        let json = report.to_json();
        assert_eq!(json["kind"], "wonder");
        assert_eq!(json["passed"], true);
        assert_eq!(json["findings"][7]["rule"], "cells");
        assert_eq!(json["findings"][7]["total"], 0);
    }

    #[test]
    fn file_size_over_64_kib_stops_early() {
        let report = validate_wonder(&vec![0; 65537], 1, 48, &[(0, 0, 0)]);
        assert_eq!(report.findings.len(), 1);
        assert_stops_at(&report, "file_size");
    }

    #[test]
    fn decode_rejects_declared_size_beyond_768_by_96() {
        for (w, h) in [(800, 96), (32, 97)] {
            let png = encode(w, h, &vec![0; (w * h * 4) as usize], false);
            let report = validate_wonder(&png, 1, 96, &[(0, 0, 0)]);
            assert_stops_at(&report, "decode");
        }
    }

    #[test]
    fn canvas_requires_width_32_times_pieces_and_listed_height() {
        let cells = [(0, 0, 0)];
        for (png, pieces, height) in [
            (atlas(1, 50, block), 1, 50),
            (atlas(24, 48, block), 25, 48),
            (atlas(2, 48, block), 1, 48),
            (atlas(1, 48, block), 1, 64),
            (atlas(1, 48, block), 0, 48),
            (atlas(1, 48, block), u32::MAX, 48),
        ] {
            let report = validate_wonder(&png, pieces, height, &cells);
            assert_stops_at(&report, "canvas");
        }
    }

    #[test]
    fn alpha_and_palette_report_positions() {
        let mut rgba = vec![0u8; 32 * 48 * 4];
        for y in 10..14 {
            for x in 10..14 {
                let i = (y * 32 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[INK[0], INK[1], INK[2], 255]);
            }
        }
        rgba[(3 * 32 + 5) * 4 + 3] = 128;
        let i = (4 * 32 + 6) * 4;
        rgba[i..i + 4].copy_from_slice(&[0x12, 0x34, 0x56, 255]);
        let report = validate_wonder(&encode(32, 48, &rgba, false), 1, 48, &[(0, 0, 0)]);

        let alpha = finding(&report, "alpha");
        assert!(!alpha.ok);
        assert_eq!(alpha.total, 1);
        assert!(alpha.details[0].contains("(5, 3)"), "{:?}", alpha.details);

        let palette = finding(&report, "palette");
        assert!(!palette.ok);
        assert_eq!(palette.total, 1);
        let detail = &palette.details[0];
        assert!(detail.contains("(6, 4)"), "{detail}");
        assert!(detail.contains("#123456"), "{detail}");
        assert!(detail.contains("最接近"), "{detail}");
    }

    #[test]
    fn coverage_lists_pieces_with_fewer_than_8_opaque_pixels() {
        // 第 0 块正好 8 个，第 1 块只有 7 个。
        let png = atlas(2, 48, |piece, x, y| {
            (y == 10 && x < 8 - piece).then_some(INK)
        });
        let report = validate_wonder(&png, 2, 48, &[(0, 0, 0), (1, 0, 1)]);
        let coverage = finding(&report, "coverage");
        assert!(!coverage.ok);
        assert_eq!(coverage.total, 1);
        assert!(
            coverage.details[0].starts_with("第 1 块"),
            "{:?}",
            coverage.details
        );
    }

    #[test]
    fn corners_require_transparent_bottom_corners_per_piece() {
        for (bad_piece, bad_x) in [(0, 0), (1, 31)] {
            let png = atlas(2, 48, |piece, x, y| {
                if (piece, x, y) == (bad_piece, bad_x, 47) {
                    Some(INK)
                } else {
                    block(piece, x, y)
                }
            });
            let report = validate_wonder(&png, 2, 48, &[(0, 0, 0), (1, 0, 1)]);
            let corners = finding(&report, "corners");
            assert!(!corners.ok);
            assert_eq!(corners.total, 1);
            assert!(
                corners.details[0].starts_with(&format!("第 {bad_piece} 块")),
                "{:?}",
                corners.details
            );
        }
    }

    #[test]
    fn cells_rule_rejects_empty_129_duplicate_out_of_range_bad_piece_and_unused_piece() {
        let png = atlas(2, 48, block);
        let full: Vec<Cell> = (0..128u8).map(|i| (i % 32, i / 32, i % 2)).collect();
        assert!(validate_wonder(&png, 2, 48, &full).passed());

        let mut too_many = full.clone();
        too_many.push((0, 4, 0));
        for (name, cells) in [
            ("空", vec![]),
            ("129 格", too_many),
            ("重复", vec![(0, 0, 0), (0, 0, 1)]),
            ("越界", vec![(32, 0, 0), (0, 0, 1)]),
            ("行越界", vec![(0, 32, 0), (0, 0, 1)]),
            ("坏块号", vec![(0, 0, 0), (1, 0, 1), (2, 0, 2)]),
            ("有块没用", vec![(0, 0, 0)]),
        ] {
            let report = validate_wonder(&png, 2, 48, &cells);
            assert!(!finding(&report, "cells").ok, "{name}");
        }
    }

    #[test]
    fn clean_atlas_strips_metadata_and_is_stable() {
        let mut rgba = vec![0u8; 32 * 48 * 4];
        for x in 0..8 {
            let i = (10 * 32 + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[INK[0], INK[1], INK[2], 255]);
        }
        // 透明像素里藏的颜色也不保留。
        rgba[..4].copy_from_slice(&[1, 2, 3, 0]);
        let png = encode(32, 48, &rgba, true);
        let has_text = |bytes: &[u8]| bytes.windows(4).any(|w| w == b"tEXt");
        assert!(has_text(&png));

        let clean = clean_atlas(&png, 1, 48, &[(0, 0, 0)]).unwrap();
        assert!(!has_text(&clean));
        assert_eq!(decode_atlas(&clean).unwrap().rgba[..4], [0; 4]);
        assert_eq!(clean_atlas(&clean, 1, 48, &[(0, 0, 0)]).unwrap(), clean);

        let report = clean_atlas(&png, 1, 64, &[(0, 0, 0)]).unwrap_err();
        assert_stops_at(&report, "canvas");
    }

    #[test]
    fn clean_atlas_of_noisiest_atlas_stays_under_the_file_limit() {
        // 最难压缩的合法图集：最大画布，每个像素在 16 色和透明里伪随机。
        let png = atlas(24, 96, |piece, x, y| {
            let mut n = (y * 768 + piece * 32 + x).wrapping_mul(0x9E37_79B1);
            n ^= n >> 15;
            n = n.wrapping_mul(0x85EB_CA6B);
            n ^= n >> 13;
            if y == 95 {
                return None;
            }
            crate::PALETTE.get((n % 17) as usize).copied()
        });
        assert!(png.len() <= WONDER_MAX_FILE_BYTES, "{}", png.len());
        let cells: Vec<Cell> = (0..24).map(|i| (i, 0, i)).collect();
        let clean = clean_atlas(&png, 24, 96, &cells).unwrap();
        assert!(validate_wonder(&clean, 24, 96, &cells).passed());
    }
}
