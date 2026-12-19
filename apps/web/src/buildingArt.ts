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
  if (kind === 'desk') {
    f(0x66371f); p.rect(cx - 5, top + 1, 2, 5); p.rect(cx + 3, top + 1, 2, 5)
    f(0xcb864a); p.rect(cx - 6, top, 12, 2)
    f(0x243137); p.rect(cx - 4, top - 6, 8, 6)
    f(0x74e9aa); p.rect(cx - 3, top - 5, 5, 1); p.rect(cx - 3, top - 3, 3, 1)
  } else if (kind === 'launchpad') {
    f(0x807a74); p.rect(cx - 7, top + 3, 14, 2)
    f(0xbebab0); p.rect(cx - 7, top + 1, 14, 2)
    f(0xc43e30); p.rect(cx - 6, top - 12, 2, 13); p.rect(cx - 4, top - 8, 2, 1)
    f(0xf4f0e6); p.rect(cx - 1, top - 10, 3, 11)
    f(0xd64234); p.rect(cx - 1, top - 13, 3, 3); p.rect(cx - 2, top - 2, 1, 3); p.rect(cx + 2, top - 2, 1, 3)
    f(0x54aade); p.rect(cx, top - 8, 1, 2)
  } else if (kind === 'lamp' || kind === 'mailbox' || kind === 'signpost') {
    f(0x482d25); p.rect(cx - 1, top - 7, 2, 12); p.rect(cx - 3, top + 4, 6, 2)
    p.rect(cx - 3, top - 8, 6, 6)
    f(0xffcc58); p.rect(cx - 2, top - 7, 4, 4)
  } else if (kind === 'bench' || kind === 'planter') {
    f(0x633626); p.rect(cx - 5, top + 2, 2, 4); p.rect(cx + 3, top + 2, 2, 4)
    f(0xcc8044); p.rect(cx - 6, top + 1, 12, 3)
    if (kind === 'bench') {
      p.rect(cx - 6, top - 3, 12, 3)
    } else {
      f(0x54772f); p.rect(cx - 5, top - 2, 10, 3)
      f(0xffbb39); p.rect(cx - 4, top - 3, 3, 2); p.rect(cx + 2, top - 4, 2, 3)
    }
  } else if (kind === 'well' || kind === 'gazebo') {
    f(0x804630); p.rect(cx - 5, top - 4, 1, 8); p.rect(cx + 4, top - 4, 1, 8)
    f(0xc39570); p.rect(cx - 6, top + 2, 12, 3)
    f(kind === 'well' ? 0xb5413a : 0x377566)
    for (let i = 0; i < 5; i++) p.rect(cx - 7 + i, top - 4 - i, 14 - 2 * i, 1)
  } else if (kind !== 'tree' && kind !== 'shop' && kind !== 'maple') {
    const b = top - 6
    f(0xc98552); p.rect(cx - 6, b + 2, 6, 8)
    f(0xa6683c); p.rect(cx, b + 2, 6, 8)
    f(kind === 'greenhouse' ? 0x569881 : 0xb5413a); for (let i = 0; i < 5; i++) p.rect(cx - 7 + i, b + 2 - i, 15 - 2 * i, 1)
    f(0x8c2e28); p.rect(cx, b - 3, 1, 5)
    f(0xffd27a); p.rect(cx - 4, b + 5, 2, 2)
    f(0x5a3a24); p.rect(cx + 2, b + 6, 2, 4)
  } else if (kind === 'tree' || kind === 'maple') {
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
