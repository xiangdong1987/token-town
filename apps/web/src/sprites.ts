// 建筑与装饰贴图。有图用图，没有（加载失败）就回退到 buildingArt 的代码绘制。
import type { Kind } from './api'
import { CONTRIB_DECOR, decorOf, iconOf } from './contrib'

/** 内置建筑种类（贡献装饰写作 c-<id>，不在这里）。 */
export type BuiltinKind = Exclude<Kind, `c-${string}`>

/** 锚点（贴图像素坐标）：地块底座菱形最宽行的水平中心，调用方把它放在地块中心 (cx, top + TILE_H / 2)。 */
export const SPRITE_ANCHOR: Record<BuiltinKind, { x: number; y: number }> = {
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

export const BUILTIN_KINDS = Object.keys(SPRITE_ANCHOR) as BuiltinKind[]

const contribKind = (id: string): Kind => `c-${id}`

/** 建造菜单可选的种类：内置的，加上未下架的贡献装饰。 */
export const SPRITE_KINDS: Kind[] = [
  ...BUILTIN_KINDS,
  ...CONTRIB_DECOR.filter((a) => !a.retired).map((a) => contribKind(a.id)),
]

/** 要预加载贴图的种类：下架的装饰已建的照样要画出来，所以含全部贡献装饰。 */
export const PRELOAD_KINDS: Kind[] = [...BUILTIN_KINDS, ...CONTRIB_DECOR.map((a) => contribKind(a.id))]

/** 贴图锚点；贡献装饰取说明文件里的 anchor_y，没有贴图的（c-unknown、未收录）给个中间值，反正用代码绘制。 */
export function anchorOf(kind: Kind): { x: number; y: number } {
  if (!kind.startsWith('c-')) return SPRITE_ANCHOR[kind as BuiltinKind]
  return { x: 16, y: decorOf(kind)?.anchorY ?? 38 }
}

export function spriteUrl(kind: Kind): string {
  return kind.startsWith('c-') ? `/assets/contrib/decor/${kind.slice(2)}.png` : `/assets/sprites/${kind}.png`
}

/** 贴图键；未加载成功返回 null。 */
export function spriteKeyFor(kind: Kind, loaded: ReadonlySet<string>): string | null {
  const key = `sprite-${kind}`
  return loaded.has(key) ? key : null
}

/** 目录里没有的贡献图标（例如更新版本里才有的）用通用图标顶替。 */
const FALLBACK_ICON = '/assets/icons/gift.png'

export const ICON_URL = (icon: string): string => {
  if (!icon.startsWith('c-')) return `/assets/icons/${icon}.png`
  return iconOf(icon) ? `/assets/contrib/icons/${icon.slice(2)}.png` : FALLBACK_ICON
}
