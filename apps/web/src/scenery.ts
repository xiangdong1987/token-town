// 岛上的随机点缀：只是画面，不占地、不能点、不影响建造和居民走路。
// 全部是纯函数：每格用（岛的种子、坐标）算一个固定的哈希，所以同一座岛对所有人、每一次都一样，
// 在别的地块上建造、铺路也不会让已有的点缀换位置。
import type { Surface } from './generated/Surface'
import { MAP_SIZE, tileToScreen } from './iso'
import { isBeach } from './terrainArt'

export type SceneryName =
  | 'daisy' | 'pink' | 'buttercup' | 'bluebell' | 'poppy' | 'tallGrass' | 'leaves' | 'fern'
  | 'pebbles' | 'rock' | 'bush' | 'berryBush' | 'stump'
  | 'shell' | 'starfish' | 'driftwood' | 'crab'
  | 'cactus' | 'dryBush' | 'desertStones'
  | 'seaRock' | 'seaRockSmall' | 'lily' | 'lilyFlower'

/** 点缀所在的地面：草地、沙滩（挨着海的陆地）、铺成沙地的地块、河面、近岸海面。 */
export type Ground = 'grass' | 'beach' | 'sand' | 'river' | 'sea'

export interface SceneryItem {
  x: number
  y: number
  name: SceneryName
  ground: Ground
  /** 相对地块中心的像素偏移，免得排成整齐的格子 */
  dx: number
  dy: number
  flip: boolean
}

export interface SceneryView {
  terrain: string[]
  /** 已建和计划中的建筑：占了的地块不放 */
  occupied: { x: number; y: number }[]
  paving?: Record<string, Surface>
  /** 画布坐标：船停的地方，礁石要让开 */
  avoid?: { sx: number; sy: number }[]
}

/** 图集帧号：与 assets/scenery-sprites.py 里 FRAMES 的顺序一致。 */
export const FRAME: Record<SceneryName, number> = {
  daisy: 0, pink: 1, buttercup: 2, bluebell: 3, poppy: 4, tallGrass: 5, leaves: 6, fern: 7,
  pebbles: 8, rock: 9, bush: 10, berryBush: 11, stump: 12,
  shell: 16, starfish: 17, driftwood: 18, crab: 19,
  cactus: 21, dryBush: 22, desertStones: 23,
  seaRock: 24, seaRockSmall: 25, lily: 26, lilyFlower: 27,
}
/** 螃蟹的两帧（迈腿）。 */
export const CRAB_FRAMES = [19, 20] as const
/** 蝴蝶的两种颜色，各两帧（开翅、合翅）。 */
export const BUTTERFLY_FRAMES = [[13, 14], [28, 29]] as const
export const FISH_FRAME = 30

const FLOWERS: ReadonlySet<SceneryName> = new Set(['daisy', 'pink', 'buttercup', 'bluebell', 'poppy'])
/** 立着的东西：和建筑、居民按前后遮挡；其余贴在地上，谁都能踩过去。 */
export const STANDING: ReadonlySet<SceneryName> = new Set(['rock', 'bush', 'berryBush', 'stump', 'cactus'])

type Table = readonly (readonly [SceneryName, number])[]

// 下面几张表决定每座岛长什么。改顺序、权重或密度，所有岛的点缀都会重新洗一遍牌（只是画面，不坏数据）。

/** 草地按 4×4 的区块分片：这一片偏花、偏石头、偏灌木，还是基本空着。空地最常见。 */
const MEADOWS: readonly { density: number; table: Table }[] = [
  { density: 0.05, table: [['tallGrass', 3], ['pebbles', 2], ['fern', 2], ['leaves', 2]] },
  { density: 0.05, table: [['tallGrass', 3], ['pebbles', 2], ['fern', 2], ['leaves', 2]] },
  { density: 0.06, table: [['tallGrass', 4], ['fern', 3], ['daisy', 1]] },
  { density: 0.3, table: [['daisy', 5], ['buttercup', 3], ['tallGrass', 2]] },
  { density: 0.28, table: [['pink', 4], ['bluebell', 3], ['poppy', 2], ['fern', 1]] },
  { density: 0.16, table: [['rock', 3], ['pebbles', 4], ['tallGrass', 2], ['fern', 1]] },
  { density: 0.18, table: [['bush', 3], ['berryBush', 2], ['fern', 2], ['leaves', 2], ['stump', 1]] },
  { density: 0.14, table: [['leaves', 5], ['stump', 1], ['tallGrass', 2], ['poppy', 1]] },
]
const BEACH: Table = [['shell', 4], ['starfish', 2], ['driftwood', 2], ['crab', 2]]
const DESERT: Table = [['cactus', 3], ['dryBush', 4], ['desertStones', 3]]
const RIVER: Table = [['lily', 3], ['lilyFlower', 1]]
const SEA: Table = [['seaRock', 2], ['seaRockSmall', 3]]
const DENSITY: Record<Exclude<Ground, 'grass'>, number> = { beach: 0.12, sand: 0.14, river: 0.08, sea: 0.045 }
const TABLE: Record<Exclude<Ground, 'grass'>, Table> = { beach: BEACH, sand: DESERT, river: RIVER, sea: SEA }

/** 礁石离船至少这么远（画布像素）。 */
const BOAT_CLEARANCE = 40

/** 固定的整数哈希：（种子、两个坐标、用途）→ 32 位无符号数。 */
function mix(seed: number, a: number, b: number, salt: number): number {
  let h = (Math.imul(seed | 0, 0x9e3779b1) ^ Math.imul(a + 0x7f4a7c15, 0x85ebca6b) ^ Math.imul(b + 0x165667b1, 0xc2b2ae35) ^ Math.imul(salt + 1, 0x27d4eb2f)) >>> 0
  h = Math.imul(h ^ (h >>> 16), 0x7feb352d)
  h = Math.imul(h ^ (h >>> 15), 0x846ca68b)
  return (h ^ (h >>> 16)) >>> 0
}

function pick(table: Table, h: number): SceneryName {
  let r = h % table.reduce((sum, [, w]) => sum + w, 0)
  for (const [name, w] of table) {
    if (r < w) return name
    r -= w
  }
  return table[0][0]
}

function tile(terrain: string[], x: number, y: number): string {
  return terrain[y]?.[x] ?? '~'
}

/** 海面离最近的陆地或河有几格（切比雪夫距离）；4 格以外一律算远。 */
function shoreDistance(terrain: string[], x: number, y: number): number {
  for (let d = 1; d <= 4; d++) {
    for (let dy = -d; dy <= d; dy++) {
      for (let dx = -d; dx <= d; dx++) {
        if (Math.max(Math.abs(dx), Math.abs(dy)) === d && tile(terrain, x + dx, y + dy) !== '~') return d
      }
    }
  }
  return Infinity
}

function groundOf(view: SceneryView, x: number, y: number): Ground | null {
  const k = tile(view.terrain, x, y)
  if (k === '=') return 'river'
  if (k === '~') {
    // 礁石离岸两到三格：贴着岸会压到崖脚和沙滩，再远就看不出是这座岛的
    const d = shoreDistance(view.terrain, x, y)
    return d === 2 || d === 3 ? 'sea' : null
  }
  const surface = view.paving?.[`${x},${y}`]
  if (surface === 'sand') return 'sand'
  if (surface && surface !== 'natural') return null
  return isBeach(view.terrain, x, y) ? 'beach' : 'grass'
}

/** 一座岛的全部点缀，按地块从上到下、从左到右排列。seed 用岛的编号。 */
export function scatter(view: SceneryView, seed: number): SceneryItem[] {
  if (!view.terrain.length) return []
  const occupied = new Set(view.occupied.map((b) => `${b.x},${b.y}`))
  const items: SceneryItem[] = []
  for (let y = 0; y < MAP_SIZE; y++) {
    for (let x = 0; x < MAP_SIZE; x++) {
      if (occupied.has(`${x},${y}`)) continue
      const ground = groundOf(view, x, y)
      if (!ground) continue
      const meadow = ground === 'grass' ? MEADOWS[mix(seed, x >> 2, y >> 2, 9) % MEADOWS.length] : null
      const density = meadow ? meadow.density : DENSITY[ground as Exclude<Ground, 'grass'>]
      if (mix(seed, x, y, 0) / 4294967296 >= density) continue
      if (ground === 'sea' && view.avoid?.length) {
        const { sx, sy } = tileToScreen(x, y)
        if (view.avoid.some((p) => Math.hypot(p.sx - sx, p.sy - sy) < BOAT_CLEARANCE)) continue
      }
      items.push({
        x,
        y,
        name: pick(meadow ? meadow.table : TABLE[ground as Exclude<Ground, 'grass'>], mix(seed, x, y, 1)),
        ground,
        dx: (mix(seed, x, y, 2) % 13) - 6,
        dy: (mix(seed, x, y, 3) % 5) - 2,
        flip: (mix(seed, x, y, 4) & 1) === 1,
      })
    }
  }
  return items
}

/** 蝴蝶绕着哪几朵花飞：最多三只，固定挑哈希最小的三朵。 */
export function butterflyHosts(items: SceneryItem[], seed: number): SceneryItem[] {
  return items
    .filter((i) => FLOWERS.has(i.name))
    .map((item) => ({ item, order: mix(seed, item.x, item.y, 7) }))
    .sort((a, b) => a.order - b.order)
    .slice(0, 3)
    .map((h) => h.item)
}

/** 蝴蝶相对花的位置（像素）与翅膀帧。phase 让每只各飞各的。 */
export function flutter(time: number, phase: number): { dx: number; dy: number; frame: 0 | 1 } {
  const t = time / 1000 + phase * 1.7
  return {
    dx: Math.round(Math.sin(t * 1.3) * 7 + Math.sin(t * 2.9 + phase) * 3),
    dy: Math.round(-10 + Math.sin(t * 1.9 + phase * 2) * 4 + Math.sin(t * 3.7) * 2),
    frame: (Math.floor((time + phase * 97) / 130) % 2) as 0 | 1,
  }
}

/** 螃蟹横着走的最远距离（像素）。 */
export const CRAB_RANGE = 6
const CRAB_CYCLE = 6000
const CRAB_WALK = 1200

/** 螃蟹：走几步、歇一会儿、再走回来。只有在走的时候换腿。 */
export function crabWalk(time: number, phase: number): { dx: number; frame: 0 | 1 } {
  const t = (((time + phase * 811) % CRAB_CYCLE) + CRAB_CYCLE) % CRAB_CYCLE
  const half = CRAB_CYCLE / 2
  const step = (Math.floor(t / 150) % 2) as 0 | 1
  if (t < CRAB_WALK) return { dx: Math.round(-CRAB_RANGE + (2 * CRAB_RANGE * t) / CRAB_WALK), frame: step }
  if (t < half) return { dx: CRAB_RANGE, frame: 0 }
  if (t < half + CRAB_WALK) return { dx: Math.round(CRAB_RANGE - (2 * CRAB_RANGE * (t - half)) / CRAB_WALK), frame: step }
  return { dx: -CRAB_RANGE, frame: 0 }
}

/** 鱼跃一次的总时长：前六成在空中，后四成只剩水花。 */
export const FISH_JUMP_MS = 1500
const FISH_AIR = FISH_JUMP_MS * 0.6

/**
 * 鱼跃：elapsed 是起跳后的毫秒数。lift 是离水面的高度；forward 是沿鱼头方向前进的距离（从 -6 到 6，
 * 往哪边游由调用方定）；pitch 是鱼头的仰角（度）：起跳时抬头为正，落水前低头为负。
 * 落水后 fish 为 false，只在落水处留一圈半径 ripple、不透明度 alpha 的水花。不在跳的时候返回 null。
 */
export function fishJump(elapsed: number): { lift: number; forward: number; pitch: number; fish: boolean; ripple: number; alpha: number } | null {
  if (elapsed < 0 || elapsed >= FISH_JUMP_MS) return null
  if (elapsed < FISH_AIR) {
    const p = elapsed / FISH_AIR
    return { lift: Math.round(14 * Math.sin(Math.PI * p)), forward: Math.round(-6 + 12 * p), pitch: 50 - 100 * p, fish: true, ripple: 0, alpha: 1 }
  }
  const p = (elapsed - FISH_AIR) / (FISH_JUMP_MS - FISH_AIR)
  return { lift: 0, forward: 6, pitch: 0, fish: false, ripple: 2 + 6 * p, alpha: 1 - p }
}

/**
 * 鱼可以跳的地方：离岸两到四格的海面（太近会压到岸，太远就不在这座岛的画面里了）。
 * reefs 是礁石所在的地块：礁石和它周围一圈不跳，免得鱼从石头里钻出来。
 */
export function fishSpots(terrain: string[], reefs: { x: number; y: number }[] = []): { x: number; y: number }[] {
  const spots: { x: number; y: number }[] = []
  if (!terrain.length) return spots
  for (let y = 0; y < MAP_SIZE; y++) {
    for (let x = 0; x < MAP_SIZE; x++) {
      if (tile(terrain, x, y) !== '~') continue
      const d = shoreDistance(terrain, x, y)
      if (d < 2 || d > 4) continue
      if (reefs.some((r) => Math.max(Math.abs(r.x - x), Math.abs(r.y - y)) <= 1)) continue
      spots.push({ x, y })
    }
  }
  return spots
}
