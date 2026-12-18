// 建筑像素画：只用填充矩形，移植自界面草图的 drawHome / drawTree / drawShop。
// 地图（Phaser Graphics）与 DOM 图标（Canvas 2D）各写一个 Painter 适配器共用。
import type { Kind } from './api'

export interface Painter {
  fill(color: number, alpha: number): void
  rect(x: number, y: number, w: number, h: number): void
}

/** 在地块菱形顶点 (cx, top) 处绘制建筑；alpha 恒为 1，半透明由适配器决定。 */
export function paintBuilding(p: Painter, kind: Kind, cx: number, top: number): void {
  const f = (c: number) => p.fill(c, 1)
  // 每个画稿像素放大成 2×2，让建筑约占一格 32 像素
  const raw = p
  p = { fill: raw.fill.bind(raw), rect: (x, y, w, h) => raw.rect(cx + (x - cx) * 2, top + (y - top) * 2, w * 2, h * 2) }
  if (kind === 'home') {
    const b = top - 6
    f(0xc98552); p.rect(cx - 6, b + 2, 6, 8)
    f(0xa6683c); p.rect(cx, b + 2, 6, 8)
    f(0xb5413a); for (let i = 0; i < 5; i++) p.rect(cx - 7 + i, b + 2 - i, 15 - 2 * i, 1)
    f(0x8c2e28); p.rect(cx, b - 3, 1, 5)
    f(0xffd27a); p.rect(cx - 4, b + 5, 2, 2)
    f(0x5a3a24); p.rect(cx + 2, b + 6, 2, 4)
  } else if (kind === 'tree') {
    const b = top - 4
    f(0x6b4a2b); p.rect(cx - 1, b + 4, 2, 6)
    f(0x2f6b33); p.rect(cx - 5, b - 4, 10, 8); p.rect(cx - 4, b - 6, 8, 12)
    f(0x4c9a45); p.rect(cx - 4, b - 5, 6, 5)
    f(0x7cc767); p.rect(cx - 3, b - 5, 2, 2)
  } else {
    const b = top - 7
    f(0x7fb7ad); p.rect(cx - 7, b + 3, 7, 9)
    f(0x5f978d); p.rect(cx, b + 3, 7, 9)
    for (let i = 0; i < 7; i++) { f(i % 2 ? 0xf6efe0 : 0xd94b45); p.rect(cx - 8 + i * 2 + 1, b + 1, 2, 3) }
    f(0xffd27a); p.rect(cx + 1, b + 6, 4, 3)
    f(0xffe9b0); p.rect(cx + 2, b + 7, 1, 1)
    f(0x4b3a2f); p.rect(cx - 5, b + 8, 3, 4)
    f(0x3b2414); p.rect(cx - 7, b - 3, 14, 4)
    f(0xf6c445); p.rect(cx - 5, b - 2, 10, 2)
  }
}
