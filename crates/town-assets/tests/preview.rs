//! 预览图测试：素材在内存里生成。

use town_assets::{AssetKind, PALETTE, preview};

struct Decoded {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// `town_assets::decode` 只收小图，预览图用 png 库直接解。
fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .map_err(|e| e.to_string())?;
    let mut rgba = vec![0u8; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).map_err(|e| e.to_string())?;
    assert_eq!(info.color_type, png::ColorType::Rgba);
    Ok(Decoded {
        width: info.width,
        height: info.height,
        rgba,
    })
}

/// 生成一张画布合法的 PNG，只在 `dots` 给出的位置有不透明像素。
fn dots_png(w: u32, h: u32, dots: &[(u32, u32, [u8; 3])]) -> Vec<u8> {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for &(x, y, c) in dots {
        let i = ((y * w + x) * 4) as usize;
        rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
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

fn decor_dot() -> Vec<u8> {
    dots_png(32, 48, &[(16, 38, PALETTE[0])])
}

#[test]
fn decor_preview_is_384x288_png() {
    let out = preview::render(AssetKind::Decor, &decor_dot(), Some(38)).unwrap();
    let img = decode(&out).unwrap();
    assert_eq!((img.width, img.height), (384, 288));
    let icon = preview::render(
        AssetKind::Icon,
        &dots_png(32, 32, &[(5, 5, PALETTE[0])]),
        None,
    )
    .unwrap();
    let img = decode(&icon).unwrap();
    assert_eq!((img.width, img.height), (384, 288));
}

#[test]
fn preview_places_anchor_on_center_tile() {
    let out = preview::render(AssetKind::Decor, &decor_dot(), Some(38)).unwrap();
    let img = decode(&out).unwrap();
    // 中间地块中心在 1 倍图 (48, 40)，放大 4 倍后是 (192, 160) 起的 4×4 块。
    let want = PALETTE[0];
    for dy in 0..4 {
        for dx in 0..4 {
            let i = (((160 + dy) * img.width + 192 + dx) * 4) as usize;
            assert_eq!(&img.rgba[i..i + 4], &[want[0], want[1], want[2], 255]);
        }
    }
    // 只有这一个 4×4 块是装饰色（左右的 home/tree 不会恰好用同色铺满一块孤立像素）。
    let hits = img
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[..3] == want[..] && p[3] == 255)
        .count();
    assert!(hits >= 16);
}

#[test]
fn anchor_shifts_asset_vertically() {
    let a = preview::render(AssetKind::Decor, &decor_dot(), Some(38)).unwrap();
    let b = preview::render(AssetKind::Decor, &decor_dot(), Some(34)).unwrap();
    assert_ne!(a, b);
}

#[test]
fn same_input_same_bytes() {
    let a = preview::render(AssetKind::Decor, &decor_dot(), Some(38)).unwrap();
    let b = preview::render(AssetKind::Decor, &decor_dot(), Some(38)).unwrap();
    assert_eq!(a, b);
}

#[test]
fn undecodable_returns_none() {
    assert!(preview::render(AssetKind::Decor, b"not a png", Some(38)).is_none());
    assert!(preview::render(AssetKind::Icon, &[], None).is_none());
}

#[test]
fn wrong_canvas_returns_none() {
    let icon_canvas = dots_png(32, 32, &[(5, 5, PALETTE[0])]);
    assert!(preview::render(AssetKind::Decor, &icon_canvas, Some(38)).is_none());
    assert!(preview::render(AssetKind::Icon, &decor_dot(), None).is_none());
}

#[test]
fn off_palette_asset_still_previews() {
    let png = dots_png(32, 48, &[(16, 38, [1, 2, 3])]);
    assert!(preview::render(AssetKind::Decor, &png, Some(38)).is_some());
}
