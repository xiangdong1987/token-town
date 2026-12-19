// 建筑与装饰贴图。有图用图，没有（加载失败）就回退到 buildingArt 的代码绘制。
import type { Kind } from './api'

/** 锚点（贴图像素坐标）：地块底座菱形最宽行的水平中心，调用方把它放在地块中心 (cx, top + TILE_H / 2)。 */
export const SPRITE_ANCHOR: Record<Kind, { x: number; y: number }> = {
  home: { x: 16, y: 33 },
  tree: { x: 16, y: 38 },
  shop: { x: 16, y: 33 },
  windmill: { x: 16, y: 37 },
  barn: { x: 16, y: 36 },
  greenhouse: { x: 16, y: 36 },
  clocktower: { x: 16, y: 39 },
  well: { x: 16, y: 39 },
  gazebo: { x: 16, y: 37 },
  bench: { x: 16, y: 39 },
  lamp: { x: 16, y: 41 },
  planter: { x: 16, y: 39 },
  desk: { x: 16, y: 38 },
  studio: { x: 16, y: 36 },
  fountain: { x: 16, y: 37 },
  fruitstall: { x: 16, y: 37 },
  mailbox: { x: 16, y: 41 },
  maple: { x: 16, y: 40 },
  signpost: { x: 16, y: 41 },
  mushrooms: { x: 16, y: 40 },
  lighthouse: { x: 16, y: 39 },
  boathouse: { x: 16, y: 36 },
  fishstall: { x: 16, y: 37 },
  fishcrate: { x: 16, y: 39 },
  lifebuoy: { x: 16, y: 40 },
  launchpad: { x: 16, y: 38 },
}

export const SPRITE_KINDS = Object.keys(SPRITE_ANCHOR) as Kind[]

export function spriteUrl(kind: Kind): string {
  return `/assets/sprites/${kind}.png`
}

/** 贴图键；未加载成功返回 null。 */
export function spriteKeyFor(kind: Kind, loaded: ReadonlySet<string>): string | null {
  const key = `sprite-${kind}`
  return loaded.has(key) ? key : null
}

export const ICON_URL = (icon: string): string => `/assets/icons/${icon}.png`
