// PixelLab 生成的建筑贴图。有图用图，没有（加载失败）就回退到 buildingArt 的代码绘制。
import type { Kind } from './api'

export const SPRITE_KINDS: Kind[] = ['home', 'tree', 'shop']

/** 贴图底边中心对准地块菱形的下顶点（调用方放在 (cx, top + TILE_H)）。 */
export const SPRITE_ANCHOR: Record<Kind, { x: number; y: number }> = {
  home: { x: 0.5, y: 1 },
  tree: { x: 0.5, y: 1 },
  shop: { x: 0.5, y: 1 },
}

export function spriteUrl(kind: Kind): string {
  return `/assets/sprites/${kind}.png`
}

/** 贴图键；未加载成功返回 null。 */
export function spriteKeyFor(kind: Kind, loaded: ReadonlySet<string>): string | null {
  const key = `sprite-${kind}`
  return loaded.has(key) ? key : null
}

export const ICON_URL = (icon: string): string => `/assets/icons/${icon}.png`
