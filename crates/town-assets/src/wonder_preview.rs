//! 奇观的拼合效果图：被占的格子铺草地，块按从后到前叠上去。
//!
//! MCP 自查和运营后台都用它。同样输入得到同样字节。
//!
//! 格 (列, 行) 的中心在 ((列 − 行) × 16, (列 + 行) × 8)，每块的
//! (16, 块高 − 8) 对准格中心。

use std::collections::BTreeMap;

use crate::Image;
use crate::preview::{BACKDROP, Canvas, GRASS_A, GRASS_B};
use crate::wonder::{Cell, GRID, WONDER_PIECE_W, decode_atlas};

/// 四周的留边（1 倍像素）。
const MARGIN: i32 = 8;
/// 输出图最长边的上限。
const MAX_SIDE: i32 = 1024;
/// 最大放大倍数。
const MAX_SCALE: i32 = 4;

/// 把一件奇观拼成效果图，返回 PNG 字节。
///
/// 图集无法解码、或画布不是 `32 × pieces` 宽、`piece_height` 高时返回 `None`；
/// 其余规则不通过时仍然出图。超出岛的格子不画，块号超出范围的格子只画草地；
/// 一个能画的格子都没有时也返回 `None`。
pub fn render_wonder(
    png: &[u8],
    pieces: u32,
    piece_height: u32,
    cells: &[Cell],
) -> Option<Vec<u8>> {
    let atlas = decode_atlas(png).ok()?;
    if pieces.checked_mul(WONDER_PIECE_W) != Some(atlas.width) || atlas.height != piece_height {
        return None;
    }

    // 键是 (列 + 行, 列)，遍历顺序就是从后到前。
    let ordered: BTreeMap<(u8, u8), u8> = cells
        .iter()
        .filter(|&&(col, row, _)| col < GRID && row < GRID)
        .map(|&(col, row, piece)| ((col + row, col), piece))
        .collect();
    let placed: Vec<(i32, i32, u8, u8)> = ordered
        .into_iter()
        .map(|((sum, col), piece)| {
            let (sum, col) = (i32::from(sum), i32::from(col));
            // (中心 x, 中心 y, 列 + 行, 块号)
            ((2 * col - sum) * 16, sum * 8, sum as u8, piece)
        })
        .collect();

    // 内容外框：每格的草地菱形和立在上面的块。
    let anchor = piece_height as i32 - 8;
    let min_x = placed.iter().map(|p| p.0).min()? - 16;
    let max_x = placed.iter().map(|p| p.0).max()? + 16;
    let min_y = placed.iter().map(|p| p.1).min()? - anchor.max(8);
    let max_y = placed.iter().map(|p| p.1).max()? + 8;
    let (w, h) = (max_x - min_x, max_y - min_y);
    // 岛内最宽的摆法正好 1024 像素，这时留边要让出来。
    let margin = MARGIN.min((MAX_SIDE - w.max(h)) / 2);
    let (w, h) = (w + 2 * margin, h + 2 * margin);
    let (left, top) = (margin - min_x, margin - min_y);

    let mut canvas = Canvas::new(w as u32, h as u32, BACKDROP);
    // 草地是平的，全部画完再立块，免得前面格子的草地盖住后面的块。
    for &(x, y, sum, _) in &placed {
        let color = if sum % 2 == 0 { GRASS_A } else { GRASS_B };
        canvas.diamond(left + x - 16, top + y - 8, color);
    }
    let sprites: Vec<Image> = (0..pieces).map(|i| sprite(&atlas, i)).collect();
    for &(x, y, _, piece) in &placed {
        if let Some(sprite) = sprites.get(usize::from(piece)) {
            canvas.blit(sprite, left + x - 16, top + y - anchor, 1);
        }
    }
    let scale = (MAX_SIDE / w.max(h)).min(MAX_SCALE);
    Some(canvas.upscale(scale as u32).encode())
}

/// 从图集里切出第 `piece` 块。
fn sprite(atlas: &Image, piece: u32) -> Image {
    let left = piece * WONDER_PIECE_W;
    let rgba = (0..atlas.height)
        .flat_map(|y| (left..left + WONDER_PIECE_W).flat_map(move |x| atlas.pixel(x, y)))
        .collect();
    Image {
        width: WONDER_PIECE_W,
        height: atlas.height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const CLEAR: [u8; 4] = [0; 4];

    /// 每块整块涂成一种颜色的图集。
    fn atlas(colors: &[[u8; 4]], height: u32) -> Vec<u8> {
        let width = colors.len() as u32 * WONDER_PIECE_W;
        let mut rgba = Vec::new();
        for _ in 0..height {
            for color in colors {
                for _ in 0..WONDER_PIECE_W {
                    rgba.extend_from_slice(color);
                }
            }
        }
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&rgba).unwrap();
        writer.finish().unwrap();
        out
    }

    /// 解码输出的效果图（它比图集大，不能用带尺寸上限的解码）。
    fn output(png: &[u8]) -> Image {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        Image {
            width: info.width,
            height: info.height,
            rgba,
        }
    }

    #[test]
    fn single_cell_is_scaled_4x() {
        let png = render_wonder(&atlas(&[RED], 48), 1, 48, &[(5, 5, 0)]).unwrap();
        let image = output(&png);
        assert_eq!((image.width, image.height), ((32 + 16) * 4, (48 + 16) * 4));
    }

    #[test]
    fn output_never_exceeds_1024() {
        let atlas = atlas(&[RED], 96);
        let longest = |cells: &[Cell]| {
            let image = output(&render_wonder(&atlas, 1, 96, cells).unwrap());
            image.width.max(image.height)
        };
        // 128 格的斜线：超出岛的格子不画。
        let line: Vec<Cell> = (0..128).map(|i| (i, i, 0)).collect();
        assert!(longest(&line) <= 1024);
        // 岛内最宽的摆法：1 倍时内容正好 1024，留边只能让出来。
        assert_eq!(longest(&[(31, 0, 0), (0, 31, 0)]), 1024);
    }

    #[test]
    fn front_piece_covers_back_piece() {
        let atlas = atlas(&[RED, BLUE], 48);
        // 输入顺序与前后无关。
        for cells in [[(5, 5, 0), (6, 6, 1)], [(6, 6, 1), (5, 5, 0)]] {
            let image = output(&render_wonder(&atlas, 2, 48, &cells).unwrap());
            // 1 倍画布上：后块占 y 8..56，前块占 y 24..72，x 都是 8..40。
            assert_eq!(image.pixel(24 * 4, 16 * 4), RED);
            assert_eq!(image.pixel(24 * 4, 40 * 4), BLUE);
        }
    }

    #[test]
    fn ground_never_covers_pieces() {
        // 前面那格的块全透明，只剩草地；它的菱形与后面的红块底部重叠。
        let atlas = atlas(&[RED, CLEAR], 48);
        let image = output(&render_wonder(&atlas, 2, 48, &[(5, 5, 0), (6, 5, 1)]).unwrap());
        // 后格中心 (0, 80)，内容左上角 (-16, 40)，留边 8。
        assert_eq!(image.pixel((12 + 24) * 4, (86 - 40 + 8) * 4), RED);
    }

    #[test]
    fn undecodable_input_returns_none() {
        let cells = [(0, 0, 0)];
        assert_eq!(render_wonder(b"not a png", 1, 48, &cells), None);
        let png = atlas(&[RED], 48);
        for (pieces, height) in [(2, 48), (1, 64), (0, 48), (u32::MAX, 48)] {
            assert_eq!(render_wonder(&png, pieces, height, &cells), None);
        }
        // 没有任何能画的格子。
        assert_eq!(render_wonder(&png, 1, 48, &[]), None);
    }
}
