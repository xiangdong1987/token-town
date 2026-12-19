//! 图片规则测试：测试图全部在内存里生成，不提交二进制样例。

use town_assets::{AssetKind, PALETTE, Report, decode, validate};

const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];

fn opaque(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

/// 按画布尺寸生成并编码 PNG；`f(x, y)` 返回 RGBA。
fn canvas_sized(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&f(x, y));
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&rgba).unwrap();
    writer.finish().unwrap();
    out
}

fn canvas(kind: AssetKind, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let (w, h) = kind.size();
    canvas_sized(w, h, f)
}

/// 居中实心块：图标 16×16，装饰 16×24（底边落在 y=40）。
fn block(kind: AssetKind) -> impl Fn(u32, u32) -> [u8; 4] {
    move |x, y| {
        let inside = match kind {
            AssetKind::Icon => (8..24).contains(&x) && (8..24).contains(&y),
            AssetKind::Decor => (8..24).contains(&x) && (17..=40).contains(&y),
        };
        if inside {
            opaque(PALETTE[0])
        } else {
            TRANSPARENT
        }
    }
}

fn finding<'a>(r: &'a Report, rule: &str) -> &'a town_assets::Finding {
    r.findings
        .iter()
        .find(|f| f.rule == rule)
        .unwrap_or_else(|| panic!("没有规则 {rule}"))
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[test]
fn valid_icon_passes() {
    let r = validate(
        AssetKind::Icon,
        &canvas(AssetKind::Icon, block(AssetKind::Icon)),
        None,
    );
    assert!(r.passed(), "{:?}", r.findings);
    assert_eq!(r.findings.len(), 7);
    assert!(r.findings.iter().all(|f| f.ok));
    assert!(r.findings.iter().all(|f| f.rule != "anchor"));
}

#[test]
fn valid_decor_passes() {
    let png = canvas(AssetKind::Decor, block(AssetKind::Decor));
    let r = validate(AssetKind::Decor, &png, Some(38));
    assert!(r.passed(), "{:?}", r.findings);
    assert_eq!(r.findings.len(), 8);
    assert!(r.findings.iter().all(|f| f.ok));
}

#[test]
fn rule_names_are_stable() {
    let png = canvas(AssetKind::Decor, block(AssetKind::Decor));
    let r = validate(AssetKind::Decor, &png, Some(38));
    let names: Vec<_> = r.findings.iter().map(|f| f.rule).collect();
    assert_eq!(
        names,
        [
            "file_size",
            "decode",
            "canvas",
            "alpha",
            "corners",
            "palette",
            "coverage",
            "anchor"
        ]
    );
}

#[test]
fn wrong_canvas_fails() {
    let png = canvas_sized(31, 32, |_, _| TRANSPARENT);
    let r = validate(AssetKind::Icon, &png, None);
    assert!(!r.passed());
    let f = finding(&r, "canvas");
    assert!(!f.ok);
    assert!(f.message.contains("32 × 32"), "{}", f.message);
    // 画布不对时，后续规则不再运行。
    assert!(r.findings.iter().all(|f| f.rule != "palette"));
}

#[test]
fn off_palette_pixel_reports_position_and_nearest() {
    let mut bad = PALETTE[3];
    bad[0] += 2;
    let png = canvas(AssetKind::Icon, |x, y| {
        if (x, y) == (12, 30) {
            opaque(bad)
        } else {
            block(AssetKind::Icon)(x, y)
        }
    });
    let r = validate(AssetKind::Icon, &png, None);
    let f = finding(&r, "palette");
    assert!(!f.ok);
    let d = &f.details[0];
    assert!(d.contains("(12, 30)"), "{d}");
    assert!(d.contains(&hex(bad)), "{d}");
    assert!(d.contains(&hex(PALETTE[3])), "{d}");
}

#[test]
fn palette_details_capped_at_ten() {
    let mut bad = PALETTE[3];
    bad[0] += 2;
    let png = canvas(AssetKind::Icon, |x, y| {
        if (y == 30 && x < 24) || (y == 29 && x < 16) {
            opaque(bad)
        } else {
            block(AssetKind::Icon)(x, y)
        }
    });
    let r = validate(AssetKind::Icon, &png, None);
    let f = finding(&r, "palette");
    assert!(!f.ok);
    assert_eq!(f.details.len(), 10);
    assert_eq!(f.total, 40);
}

#[test]
fn semi_transparent_fails() {
    let png = canvas(AssetKind::Icon, |x, y| {
        if (x, y) == (10, 10) {
            [PALETTE[0][0], PALETTE[0][1], PALETTE[0][2], 128]
        } else {
            block(AssetKind::Icon)(x, y)
        }
    });
    let r = validate(AssetKind::Icon, &png, None);
    assert!(!finding(&r, "alpha").ok);
}

#[test]
fn opaque_corner_fails() {
    let png = canvas(AssetKind::Icon, |x, y| {
        if (x, y) == (0, 0) {
            opaque(PALETTE[0])
        } else {
            block(AssetKind::Icon)(x, y)
        }
    });
    let r = validate(AssetKind::Icon, &png, None);
    assert!(!finding(&r, "corners").ok);
}

#[test]
fn too_sparse_fails() {
    // 39 个不透明像素：13 × 3。
    let png = canvas(AssetKind::Icon, |x, y| {
        if (10..23).contains(&x) && (10..13).contains(&y) {
            opaque(PALETTE[0])
        } else {
            TRANSPARENT
        }
    });
    let r = validate(AssetKind::Icon, &png, None);
    let f = finding(&r, "coverage");
    assert!(!f.ok);
    assert_eq!(f.total, 39);
}

#[test]
fn anchor_out_of_range_fails() {
    let png = canvas(AssetKind::Decor, block(AssetKind::Decor));
    let r = validate(AssetKind::Decor, &png, Some(42));
    assert!(!finding(&r, "anchor").ok);
}

#[test]
fn floating_decor_fails() {
    let png = canvas(AssetKind::Decor, |x, y| {
        if (8..24).contains(&x) && (10..=30).contains(&y) {
            opaque(PALETTE[0])
        } else {
            TRANSPARENT
        }
    });
    let r = validate(AssetKind::Decor, &png, Some(38));
    assert!(!finding(&r, "anchor").ok);
}

#[test]
fn decor_without_anchor_fails() {
    let png = canvas(AssetKind::Decor, block(AssetKind::Decor));
    let r = validate(AssetKind::Decor, &png, None);
    let f = finding(&r, "anchor");
    assert!(!f.ok);
    assert!(f.message.contains("anchor_y"), "{}", f.message);
}

#[test]
fn oversize_file_fails() {
    let big = vec![0u8; 16 * 1024 + 1];
    let r = validate(AssetKind::Icon, &big, None);
    assert!(!r.passed());
    assert!(!finding(&r, "file_size").ok);
    assert!(r.findings.iter().all(|f| f.rule != "decode"));
}

fn png_with(
    w: u32,
    h: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
    palette: bool,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(color);
    enc.set_depth(depth);
    if palette {
        enc.set_palette(vec![0, 0, 0, 255, 255, 255]);
    }
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// 只有签名与 IHDR 的 PNG，声称很大的尺寸。
fn huge_header_png() -> Vec<u8> {
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(b"IHDR");
    ihdr.extend_from_slice(&60000u32.to_be_bytes());
    ihdr.extend_from_slice(&60000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(&ihdr);
    out.extend_from_slice(&crc32(&ihdr).to_be_bytes());
    out
}

fn apng() -> Vec<u8> {
    let frame = vec![0u8; 32 * 32 * 4];
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 32, 32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_animated(2, 0).unwrap();
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&frame).unwrap();
    writer.write_image_data(&frame).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn rejects_malformed_png_without_panic() {
    let valid = canvas(AssetKind::Icon, block(AssetKind::Icon));
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("gif", b"GIF89a\x01\x00\x01\x00".to_vec()),
        ("truncated", valid[..valid.len() / 2].to_vec()),
        (
            "16bit",
            png_with(
                32,
                32,
                png::ColorType::Rgba,
                png::BitDepth::Sixteen,
                &vec![0; 32 * 32 * 8],
                false,
            ),
        ),
        (
            "indexed",
            png_with(
                32,
                32,
                png::ColorType::Indexed,
                png::BitDepth::Eight,
                &vec![0; 32 * 32],
                true,
            ),
        ),
        ("huge", huge_header_png()),
        ("apng", apng()),
    ];
    for (name, bytes) in cases {
        let err = decode(&bytes)
            .err()
            .unwrap_or_else(|| panic!("{name} 应解码失败"));
        assert!(
            err.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "{name}: {err}"
        );
        let r = validate(AssetKind::Icon, &bytes, None);
        assert!(!r.passed(), "{name}");
        assert!(!finding(&r, "decode").ok, "{name}");
    }
}

#[test]
fn decode_returns_rgba() {
    let img = decode(&canvas(AssetKind::Icon, block(AssetKind::Icon))).unwrap();
    assert_eq!((img.width, img.height), (32, 32));
    assert_eq!(img.rgba.len(), 32 * 32 * 4);
}

#[test]
fn kind_round_trips_and_report_json_shape() {
    assert_eq!("icon".parse::<AssetKind>().unwrap(), AssetKind::Icon);
    assert_eq!("decor".parse::<AssetKind>().unwrap(), AssetKind::Decor);
    assert!("x".parse::<AssetKind>().is_err());
    assert_eq!(AssetKind::Decor.as_str(), "decor");
    assert_eq!(AssetKind::Icon.size(), (32, 32));
    assert_eq!(AssetKind::Decor.size(), (32, 48));

    let r = validate(AssetKind::Icon, b"GIF89a", None);
    let j = r.to_json();
    assert_eq!(j["kind"], "icon");
    assert_eq!(j["passed"], false);
    let f = &j["findings"][1];
    assert_eq!(f["rule"], "decode");
    assert_eq!(f["ok"], false);
    assert!(f["message"].is_string());
    assert!(f["details"].is_array());
    assert!(f["total"].is_number());
}

#[test]
fn palette_is_sixteen_distinct_colours_dark_to_light() {
    let mut seen = std::collections::HashSet::new();
    for c in PALETTE {
        assert!(seen.insert(c));
    }
    let lum = |c: [u8; 3]| 299 * u32::from(c[0]) + 587 * u32::from(c[1]) + 114 * u32::from(c[2]);
    assert!(PALETTE.windows(2).all(|w| lum(w[0]) <= lum(w[1])));
}
