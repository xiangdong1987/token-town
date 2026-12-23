//! 校验预览图：把素材摆进一个简易场景，输出固定 384×288 的 PNG。
//!
//! 底图全部由代码绘制，不提交截图。输出不限调色板，但同样输入得到同样字节
//! （固定压缩设置，不写时间戳等元数据）。

use std::sync::OnceLock;

use crate::{AssetKind, Image, decode};

const OUT_W: u32 = 384;
const OUT_H: u32 = 288;

/// 装饰缺少 `anchor_y` 时使用的显示锚点。
const DEFAULT_ANCHOR: u8 = 38;
/// 左右两侧参照物的锚点，取自 `apps/web/src/sprites.ts`。
const HOME_ANCHOR: i32 = 33;
const TREE_ANCHOR: i32 = 38;

// 地块主色，取自 `apps/web/src/terrainArt.ts`。
pub(crate) const GRASS_A: [u8; 3] = [0x86, 0xc3, 0x5a];
pub(crate) const GRASS_B: [u8; 3] = [0x7b, 0xb8, 0x51];
const SAND_A: [u8; 3] = [0xe3, 0xbd, 0x80];
const SAND_B: [u8; 3] = [0xee, 0xd4, 0xa1];
pub(crate) const BACKDROP: [u8; 3] = [0xcf, 0xe8, 0xef];

// 图标预览的木色面板。
const PANEL: [u8; 3] = [0xb5, 0x83, 0x52];
const CARD: [u8; 3] = [0xf3, 0xe2, 0xc0];
const CARD_EDGE: [u8; 3] = [0x7a, 0x52, 0x2e];
const CARD_FOCUS: [u8; 3] = [0xfb, 0xf1, 0xd8];
const FOCUS_EDGE: [u8; 3] = [0xe0, 0x9a, 0x2c];

/// 场景放大倍数（装饰预览整体）。
const SCENE_SCALE: u32 = 4;
/// 图标卡片里的放大倍数。
const ICON_SCALE: u32 = 3;

/// 右下角可画的 RGBA 画布。
pub(crate) struct Canvas {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Canvas {
    pub(crate) fn new(w: u32, h: u32, bg: [u8; 3]) -> Self {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            rgba.extend_from_slice(&[bg[0], bg[1], bg[2], 255]);
        }
        Canvas { w, h, rgba }
    }

    fn put(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        self.rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.put(xx, yy, c);
            }
        }
    }

    /// 带 1 倍边框的矩形（边框厚度按 `edge` 像素）。
    fn framed(&mut self, [x, y, w, h]: [i32; 4], edge: i32, fill: [u8; 3], line: [u8; 3]) {
        self.rect(x, y, w, h, line);
        self.rect(x + edge, y + edge, w - 2 * edge, h - 2 * edge, fill);
    }

    /// 32×16 等距菱形，`(x, y)` 为外框左上角。
    pub(crate) fn diamond(&mut self, x: i32, y: i32, c: [u8; 3]) {
        for dy in 0..16 {
            let half = 2 * (if dy < 8 { dy + 1 } else { 16 - dy });
            for dx in (16 - half)..(16 + half) {
                self.put(x + dx, y + dy, c);
            }
        }
    }

    /// 把素材按 `scale` 倍最近邻放大后叠到 `(x, y)`，做标准 alpha 混合。
    pub(crate) fn blit(&mut self, img: &Image, x: i32, y: i32, scale: u32) {
        for sy in 0..img.height {
            for sx in 0..img.width {
                let i = ((sy * img.width + sx) * 4) as usize;
                let p = &img.rgba[i..i + 4];
                if p[3] == 0 {
                    continue;
                }
                for oy in 0..scale {
                    for ox in 0..scale {
                        let px = x + (sx * scale + ox) as i32;
                        let py = y + (sy * scale + oy) as i32;
                        self.blend(px, py, [p[0], p[1], p[2]], p[3]);
                    }
                }
            }
        }
    }

    fn blend(&mut self, x: i32, y: i32, c: [u8; 3], a: u8) {
        if a == 255 {
            return self.put(x, y, c);
        }
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        let a = u32::from(a);
        for k in 0..3 {
            let dst = u32::from(self.rgba[i + k]);
            self.rgba[i + k] = ((u32::from(c[k]) * a + dst * (255 - a) + 127) / 255) as u8;
        }
    }

    /// 最近邻放大整幅画布。
    pub(crate) fn upscale(&self, n: u32) -> Canvas {
        let mut out = Canvas::new(self.w * n, self.h * n, [0, 0, 0]);
        for y in 0..out.h {
            for x in 0..out.w {
                let s = (((y / n) * self.w + x / n) * 4) as usize;
                let d = ((y * out.w + x) * 4) as usize;
                out.rgba[d..d + 4].copy_from_slice(&self.rgba[s..s + 4]);
            }
        }
        out
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, self.w, self.h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Balanced);
        enc.set_filter(png::Filter::Sub);
        let mut writer = enc.write_header().expect("PNG 头写入内存不会失败");
        writer
            .write_image_data(&self.rgba)
            .expect("PNG 数据写入内存不会失败");
        writer.finish().expect("PNG 收尾写入内存不会失败");
        out
    }
}

// 参照用的四张内置原画。为了让本 crate 自给自足（Docker 的服务端构建阶段不含 apps/web），
// 这里嵌入的是 `crates/town-assets/assets/` 下的副本，原件在 `apps/web/public/assets/`；
// 测试 `embedded_copies_match_web_originals` 保证两边一致。
const HOME_PNG: &[u8] = include_bytes!("../assets/home.png");
const TREE_PNG: &[u8] = include_bytes!("../assets/tree.png");
const COFFEE_PNG: &[u8] = include_bytes!("../assets/coffee.png");
const BREAD_PNG: &[u8] = include_bytes!("../assets/bread.png");

/// 内置的游戏原画，用作参照物。解码失败说明仓库里的资源坏了，直接 panic。
fn builtin(cell: &'static OnceLock<Image>, bytes: &'static [u8]) -> &'static Image {
    cell.get_or_init(|| decode(bytes).expect("内置参照素材必须是 8 位 RGBA PNG"))
}

fn home() -> &'static Image {
    static C: OnceLock<Image> = OnceLock::new();
    builtin(&C, HOME_PNG)
}

fn tree() -> &'static Image {
    static C: OnceLock<Image> = OnceLock::new();
    builtin(&C, TREE_PNG)
}

fn coffee() -> &'static Image {
    static C: OnceLock<Image> = OnceLock::new();
    builtin(&C, COFFEE_PNG)
}

fn bread() -> &'static Image {
    static C: OnceLock<Image> = OnceLock::new();
    builtin(&C, BREAD_PNG)
}

/// 渲染校验预览图，返回 384×288 的 PNG 字节。
///
/// 素材无法解码、或画布不是该种类要求的尺寸时返回 `None`；调色板、alpha 等
/// 其余规则不通过时仍然出图（预览正是为了让作者看到问题在哪）。
/// 装饰的 `anchor_y` 缺省时按 38 摆放。
pub fn render(kind: AssetKind, png: &[u8], anchor_y: Option<u8>) -> Option<Vec<u8>> {
    let image = decode(png).ok()?;
    if (image.width, image.height) != kind.size() {
        return None;
    }
    let canvas = match kind {
        AssetKind::Decor => decor_scene(&image, anchor_y.unwrap_or(DEFAULT_ANCHOR)),
        AssetKind::Icon => icon_cards(&image),
    };
    Some(canvas.encode())
}

/// 3×3 等距地块，中间贴待验装饰，左右贴 home 与 tree，整体放大 4 倍。
fn decor_scene(image: &Image, anchor_y: u8) -> Canvas {
    let (w, h) = (OUT_W / SCENE_SCALE, OUT_H / SCENE_SCALE);
    let mut c = Canvas::new(w, h, BACKDROP);
    // 菱形外框左上角：中间列的地块 x 起点为 (w - 32) / 2，整体靠下留出高装饰的空间。
    let origin_x = (w as i32 - 32) / 2;
    let origin_y = 16;
    let tile_xy = |tx: i32, ty: i32| (origin_x + (tx - ty) * 16, origin_y + (tx + ty) * 8);

    // 由后向前画：按 x + y 从小到大。
    for sum in 0..=4 {
        for ty in 0..3 {
            let tx = sum - ty;
            if !(0..3).contains(&tx) {
                continue;
            }
            let (x, y) = tile_xy(tx, ty);
            let sand = tx + ty >= 3;
            let a = (tx + ty) % 2 == 0;
            let color = match (sand, a) {
                (true, true) => SAND_A,
                (true, false) => SAND_B,
                (false, true) => GRASS_A,
                (false, false) => GRASS_B,
            };
            c.diamond(x, y, color);
        }
    }

    // 素材的 (16, anchor) 对齐地块中心 (x + 16, y + 8)。
    let place = |c: &mut Canvas, img: &Image, tx: i32, ty: i32, anchor: i32| {
        let (x, y) = tile_xy(tx, ty);
        c.blit(img, x + 16 - 16, y + 8 - anchor, 1);
    };
    place(&mut c, home(), 0, 2, HOME_ANCHOR);
    place(&mut c, tree(), 2, 0, TREE_ANCHOR);
    place(&mut c, image, 1, 1, i32::from(anchor_y));
    c.upscale(SCENE_SCALE)
}

/// 木色面板上三张卡片：咖啡、待验图标、面包，每张下方再画 1 倍原尺寸。
fn icon_cards(image: &Image) -> Canvas {
    let mut c = Canvas::new(OUT_W, OUT_H, PANEL);
    let (card_w, card_h, gap) = (112i32, 200i32, 8i32);
    let left = (OUT_W as i32 - (3 * card_w + 2 * gap)) / 2;
    let top = 44;
    let icons = [coffee(), image, bread()];
    for (i, icon) in icons.into_iter().enumerate() {
        let x = left + i as i32 * (card_w + gap);
        let focus = i == 1;
        let (fill, edge) = if focus {
            (CARD_FOCUS, FOCUS_EDGE)
        } else {
            (CARD, CARD_EDGE)
        };
        c.framed([x, top, card_w, card_h], 4, fill, edge);
        let big = ICON_SCALE as i32 * 32;
        c.blit(icon, x + (card_w - big) / 2, top + 16, ICON_SCALE);
        c.blit(icon, x + (card_w - 32) / 2, top + 16 + big + 24, 1);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 嵌入的副本必须与网页原件逐字节相同；原件不存在（例如 Docker 构建）时跳过。
    #[test]
    fn embedded_copies_match_web_originals() {
        let web =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/public/assets");
        for (rel, embedded) in [
            ("sprites/home.png", HOME_PNG),
            ("sprites/tree.png", TREE_PNG),
            ("icons/coffee.png", COFFEE_PNG),
            ("icons/bread.png", BREAD_PNG),
        ] {
            let Ok(original) = std::fs::read(web.join(rel)) else {
                continue;
            };
            assert!(
                original == embedded,
                "crates/town-assets/assets/ 里的副本与 apps/web/public/assets/{rel} 不一致，请重新拷贝"
            );
        }
    }
}
