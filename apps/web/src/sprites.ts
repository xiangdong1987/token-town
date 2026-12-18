// PixelLab 生成的建筑贴图。有图用图，没有（加载失败）就回退到 buildingArt 的代码绘制。
import type { Kind } from './api'

export const SPRITE_KINDS: Kind[] = ['home', 'tree', 'shop']

/** 锚点（贴图像素坐标）：地块底座菱形最宽行的水平中心，调用方把它放在地块中心 (cx, top + TILE_H / 2)。 */
export const SPRITE_ANCHOR: Record<Kind, { x: number; y: number }> = {
  home: { x: 16, y: 33 },
  tree: { x: 16, y: 38 },
  shop: { x: 16, y: 33 },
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
