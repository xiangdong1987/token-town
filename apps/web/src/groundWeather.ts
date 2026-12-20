// 天气落到地面上：下雪积雪、下雨有水坑。只是画面，不影响建造、走路或任何规则。
// 全部是纯函数：水坑的位置按地块坐标哈希固定，同一座岛对所有人、每一次下雨都在同样的地方。
import type { Surface } from './generated/Surface'
import { MAP_SIZE } from './iso'
import { isBeach, tileHash } from './terrainArt'
import type { Weather } from './weather'

/** 陆地上的一格，按表面分类：积雪和水坑的画法不同。 */
export type GroundKind = 'grass' | 'beach' | 'paved' | 'river'

export interface GroundTile {
  x: number
  y: number
  kind: GroundKind
}

export interface Puddle {
  x: number
  y: number
  /** 相对地块中心的像素偏移，免得排成整齐的格子 */
  dx: number
  dy: number
  /** 0 小、1 大 */
  size: 0 | 1
  /** 涟漪的起始相位（毫秒） */
  phase: number
}

/** 所有陆地和河面格。 */
export function groundTiles(terrain: string[], paving?: Record<string, Surface>): GroundTile[] {
  const tiles: GroundTile[] = []
  for (let y = 0; y < MAP_SIZE; y++) {
    for (let x = 0; x < MAP_SIZE; x++) {
      const k = terrain[y]?.[x]
      if (k === '=') tiles.push({ x, y, kind: 'river' })
      else if (k === '.') {
        const surface = paving?.[`${x},${y}`]
        const kind = surface && surface !== 'natural' ? 'paved' : isBeach(terrain, x, y) ? 'beach' : 'grass'
        tiles.push({ x, y, kind })
      }
    }
  }
  return tiles
}

/** 大约七分之一的空地会积水；沙滩渗水快、河本身就是水，都不积。建筑底下不放。 */
export function puddles(
  terrain: string[],
  paving: Record<string, Surface> | undefined,
  occupied: { x: number; y: number }[],
): Puddle[] {
  const taken = new Set(occupied.map((o) => `${o.x},${o.y}`))
  const result: Puddle[] = []
  for (const tile of groundTiles(terrain, paving)) {
    if (tile.kind === 'river' || tile.kind === 'beach' || taken.has(`${tile.x},${tile.y}`)) continue
    const h = tileHash(tile.x, tile.y)
    if ((h >>> 4) % 7 !== 0) continue
    result.push({
      x: tile.x,
      y: tile.y,
      dx: ((h >>> 12) % 7) - 3,
      dy: ((h >>> 16) % 3) - 1,
      size: (h >>> 20) % 3 === 0 ? 1 : 0,
      phase: (h >>> 8) % 1700,
    })
  }
  return result
}

/** 积雪、积水从无到满、从满到无各要多久（毫秒）：雪落得慢、化得也慢；水坑积得快、干得慢。 */
export const FADE = {
  snow: { rise: 6000, fall: 5000 },
  rain: { rise: 3000, fall: 7000 },
} as const

/** 把覆盖程度 level（0–1）朝目标推进 delta 毫秒。 */
export function approach(level: number, on: boolean, delta: number, fade: { rise: number; fall: number }): number {
  return on ? Math.min(1, level + delta / fade.rise) : Math.max(0, level - delta / fade.fall)
}

/** 当前天气下，积雪与积水各自该往满走还是往空走。 */
export function targets(sky: Weather): { snow: boolean; rain: boolean } {
  return { snow: sky === 'snow', rain: sky === 'rain' }
}

/** 雨点落进水坑的一圈涟漪：每隔一段时间从中心散开再消失；没有涟漪时为 null。 */
export const RIPPLE_EVERY = 1700
const RIPPLE_LIFE = 900
export function ripple(time: number, phase: number): { r: number; alpha: number } | null {
  const t = (time + phase) % RIPPLE_EVERY
  if (t >= RIPPLE_LIFE) return null
  const p = t / RIPPLE_LIFE
  return { r: 1 + Math.floor(p * 5), alpha: 1 - p }
}
