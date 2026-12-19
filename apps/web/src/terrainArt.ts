import type { Surface } from './generated/Surface'
// 像素地形绘制：移植自界面草图（菱形逐行、沙滩、土坡、草丛、小花、河面亮纹、海面闪光）。
import type Phaser from 'phaser'
import { MAP_SIZE, ORIGIN_X, ORIGIN_Y, TILE_H, TILE_W, WORLD_H, WORLD_W } from './iso'

function at(terrain: string[], x: number, y: number): string {
  return terrain[y]?.[x] ?? '~'
}

/** 草地且上下左右任一邻格是海：只用于绘制，不是规则。 */
export function isBeach(terrain: string[], x: number, y: number): boolean {
  if (at(terrain, x, y) !== '.') return false
  return [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dy]) => at(terrain, x + dx, y + dy) === '~')
}

export function tileTop(x: number, y: number): { cx: number; top: number } {
  return { cx: ORIGIN_X + ((x - y) * TILE_W) / 2, top: ORIGIN_Y + ((x + y) * TILE_H) / 2 }
}

/** 菱形第 row 行的宽度。 */
export function rowWidth(row: number): number {
  return row < TILE_H / 2 ? (row + 1) * 4 : (TILE_H - row) * 4
}

/** 每格固定的整数哈希，用来零散地点缀草丛和小花（取模线性组合会在等距投影里排成竖条）。 */
function tileHash(x: number, y: number): number {
  let h = ((x * 73856093) ^ (y * 19349663)) >>> 0
  // 再搅拌一次，避免 x 或 y 为 0 时退化成按另一坐标取模
  h = Math.imul(h ^ (h >>> 16), 0x45d9f3b)
  return (h ^ (h >>> 16)) >>> 0
}

export function hasTuft(x: number, y: number): boolean {
  return tileHash(x, y) % 5 === 0
}

export function hasFlower(x: number, y: number): boolean {
  return (tileHash(x, y) >>> 8) % 11 === 0
}

function rng(seed: number): () => number {
  let s = seed
  return () => (s = (s * 1103515245 + 12345) % 2147483648) / 2147483648
}

const C = {
  sea: 0x2f6f98, spark: 0x7fc4e8,
  dirt: 0x8b5a3c, dirtDark: 0x6e4430,
  river: 0x4fa6d4, riverLight: 0xb8e4f5,
  beachA: 0xecd8a0, beachB: 0xe4cd92,
  grassA: 0x86c35a, grassB: 0x7bb851, tuft: 0x5f9a3e, flower: 0xf2e27a,
}

function diamond(g: Phaser.GameObjects.Graphics, cx: number, top: number, color: number) {
  g.fillStyle(color, 1)
  for (let row = 0; row < TILE_H; row++) {
    const w = rowWidth(row)
    g.fillRect(cx - w / 2, top + row, w, 1)
  }
}

const palette = {
  stone: [0x78838b, 0xb9c4c5, 0xd7dedd],
  brick: [0x9e5746, 0xd78564, 0xf3b080],
  wood: [0x805038, 0xb37b48, 0xe7b777],
  sand: [0xe3bd80, 0xeed4a1, 0xffe6af],
}

function pave(g: Phaser.GameObjects.Graphics, cx: number, top: number, surface: Exclude<Surface, 'natural'>, hash: number) {
  const [joint, face, edge] = palette[surface]
  diamond(g, cx, top, face)
  // 以地块中心为原点，把屏幕像素投回两条等距轴，拼接相邻地砖的灰缝。
  for (let row = 0; row < TILE_H; row++) {
    const half = rowWidth(row) / 2
    for (let dx = -half; dx < half; dx++) {
      const u = dx + row * 2 + 32, v = row * 2 - dx + 32
      const grain = (hash + row * 137 + dx * 73) % 61
      const seam = surface === 'wood' ? v % 8 < 2 || u % 32 === 0
        : surface === 'sand' ? grain === 0
        : v % 8 < 2 || (u + 8 * Math.floor(v / 8)) % 16 < 2
      const highlight = surface === 'sand' ? grain === 1 : v % 8 === 2
      if (seam || highlight) g.fillStyle(seam ? joint : edge, 1).fillRect(cx + dx, top + row, 1, 1)
    }
  }
}

/** 整座岛的地形。t 为毫秒时间，驱动河面亮纹与海面闪光。 */
export function drawTerrain(g: Phaser.GameObjects.Graphics, terrain: string[], t: number, paving?: Record<string, Surface>): void {
  g.clear()
  // 海面闪光
  const rs = rng(3)
  g.fillStyle(C.spark, 1)
  for (let i = 0; i < 110; i++) {
    const x = Math.floor(rs() * (WORLD_W + 128)) - 64
    const y = Math.floor(rs() * (WORLD_H + 96)) - 40
    const p = Math.floor(rs() * 40)
    if ((Math.floor(t / 300) + p) % 40 < 6) g.fillRect(x, y, 6, 2)
  }
  for (let y = 0; y < MAP_SIZE; y++) {
    for (let x = 0; x < MAP_SIZE; x++) {
      const k = at(terrain, x, y)
      if (k === '~') continue
      const { cx, top } = tileTop(x, y)
      // 岛边缘的土坡厚度
      if (at(terrain, x, y + 1) === '~' || at(terrain, x + 1, y) === '~') {
        g.fillStyle(C.dirt, 1); g.fillRect(cx - 16, top + 8, 32, 8)
        g.fillStyle(C.dirtDark, 1); g.fillRect(cx, top + 8, 16, 8)
      }
      const surface = paving?.[`${x},${y}`]
      if (k === '.' && surface && surface !== 'natural') {
        pave(g, cx, top, surface, tileHash(x, y))
      } else if (k === '=') {
        diamond(g, cx, top, C.river)
        if ((y + Math.floor(t / 400)) % 3 === 0) { g.fillStyle(C.riverLight, 1); g.fillRect(cx - 6, top + 6, 8, 2) }
      } else if (isBeach(terrain, x, y)) {
        diamond(g, cx, top, (x + y) % 2 ? C.beachA : C.beachB)
      } else {
        diamond(g, cx, top, (x + y) % 2 ? C.grassA : C.grassB)
        if (hasTuft(x, y)) { g.fillStyle(C.tuft, 1); g.fillRect(cx - 4, top + 6, 2, 4); g.fillRect(cx + 2, top + 8, 2, 2) }
        if (hasFlower(x, y)) { g.fillStyle(C.flower, 1); g.fillRect(cx + 6, top + 6, 2, 2) }
      }
    }
  }
}
