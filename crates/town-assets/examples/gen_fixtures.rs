//! 生成三张通过校验的示例 PNG，供测试与文档使用。
//!
//! 用法：`cargo run -p town-assets --example gen_fixtures -- <out_dir>`

use std::path::Path;

use town_assets::{AssetKind, PALETTE, validate};

// 调色板索引（按明度从暗到亮），颜色不在这里写死。
const OUTLINE: usize = 0;
const WOOD_DARK: usize = 1;
const GREEN_DARK: usize = 3;
const RED: usize = 5;
const WOOD: usize = 6;
const ORANGE: usize = 9;
const YELLOW: usize = 13;
const CREAM: usize = 15;

type Canvas = Vec<Vec<Option<usize>>>;

fn blank(kind: AssetKind) -> Canvas {
    let (w, h) = kind.size();
    vec![vec![None; w as usize]; h as usize]
}

fn fill(c: &mut Canvas, x0: usize, y0: usize, x1: usize, y1: usize, color: usize) {
    for row in c.iter_mut().take(y1 + 1).skip(y0) {
        for px in row.iter_mut().take(x1 + 1).skip(x0) {
            *px = Some(color);
        }
    }
}

/// 给所有不透明像素的四邻空白处描一圈轮廓色。
fn outline(c: &mut Canvas) {
    let snapshot = c.clone();
    let (h, w) = (snapshot.len(), snapshot[0].len());
    for y in 0..h {
        for x in 0..w {
            if snapshot[y][x].is_some() {
                continue;
            }
            let near = (x > 0 && snapshot[y][x - 1].is_some())
                || (x + 1 < w && snapshot[y][x + 1].is_some())
                || (y > 0 && snapshot[y - 1][x].is_some())
                || (y + 1 < h && snapshot[y + 1][x].is_some());
            if near {
                c[y][x] = Some(OUTLINE);
            }
        }
    }
}

/// 五角星：中心一块黄色菱形加四个尖角。
fn star() -> Canvas {
    let mut c = blank(AssetKind::Icon);
    for y in 6..26i32 {
        for x in 6..26i32 {
            let (dx, dy) = ((x - 15).abs(), (y - 15).abs());
            let body = dx + dy <= 6;
            let arms = (dx <= 1 && dy <= 9) || (dy <= 1 && dx <= 9);
            if body || arms {
                c[y as usize][x as usize] = Some(YELLOW);
            }
            if dx + dy <= 2 {
                c[y as usize][x as usize] = Some(ORANGE);
            }
        }
    }
    outline(&mut c);
    c
}

/// 木箱：木色箱体、深色板条与红色封条，底边落在 y=40。
fn crate_art() -> Canvas {
    let mut c = blank(AssetKind::Decor);
    fill(&mut c, 7, 24, 24, 39, WOOD);
    fill(&mut c, 7, 24, 24, 25, WOOD_DARK);
    fill(&mut c, 7, 38, 24, 39, WOOD_DARK);
    fill(&mut c, 7, 24, 8, 39, WOOD_DARK);
    fill(&mut c, 23, 24, 24, 39, WOOD_DARK);
    for i in 0..14 {
        c[26 + i][9 + i] = Some(WOOD_DARK);
    }
    fill(&mut c, 14, 30, 17, 33, RED);
    fill(&mut c, 10, 27, 13, 27, CREAM);
    outline(&mut c);
    c
}

/// 旧盆栽：陶盆加绿叶，底边同样落在 y=40。
fn old_art() -> Canvas {
    let mut c = blank(AssetKind::Decor);
    fill(&mut c, 9, 32, 22, 39, ORANGE);
    fill(&mut c, 8, 30, 23, 32, WOOD);
    fill(&mut c, 9, 36, 22, 39, RED);
    for (x0, y0, x1, y1) in [(12, 14, 19, 29), (8, 18, 13, 25), (18, 18, 23, 25)] {
        fill(&mut c, x0, y0, x1, y1, GREEN_DARK);
    }
    fill(&mut c, 14, 16, 17, 22, CREAM);
    outline(&mut c);
    c
}

fn encode(c: &Canvas) -> Vec<u8> {
    let (h, w) = (c.len() as u32, c[0].len() as u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in c {
        for px in row {
            match px {
                Some(i) => {
                    rgba.extend_from_slice(&[PALETTE[*i][0], PALETTE[*i][1], PALETTE[*i][2], 255])
                }
                None => rgba.extend_from_slice(&[0, 0, 0, 0]),
            }
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("写 PNG 头");
    writer.write_image_data(&rgba).expect("写 PNG 数据");
    writer.finish().expect("结束 PNG");
    out
}

fn write(dir: &Path, rel: &str, kind: AssetKind, art: &Canvas) {
    let bytes = encode(art);
    let report = validate(kind, &bytes, Some(38));
    assert!(report.passed(), "{rel} 未通过校验：{:?}", report.findings);
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("有父目录")).expect("建目录");
    std::fs::write(&path, bytes).expect("写文件");
    println!("已生成 {}", path.display());
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .expect("用法：gen_fixtures <out_dir>");
    let dir = Path::new(&dir);
    write(dir, "icons/test-star.png", AssetKind::Icon, &star());
    write(dir, "decor/test-crate.png", AssetKind::Decor, &crate_art());
    write(dir, "decor/test-old.png", AssetKind::Decor, &old_art());
}
