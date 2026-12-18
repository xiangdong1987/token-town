// 像素地形绘制：移植自界面草图（菱形逐行、沙滩、土坡、草丛、小花、河面亮纹、海面闪光）。
import type Phaser from 'phaser'
import { MAP_SIZE, ORIGIN_X, ORIGIN_Y, TILE_H, TILE_W } from './iso'

const WORLD_W = MAP_SIZE * TILE_W
const WORLD_H = MAP_SIZE * TILE_H + 24

/** 能放下整座岛的最大整数倍缩放，范围 1~4。 */
export function fitZoom(viewW: number, viewH: number): number {
  const z = Math.floor(Math.min(viewW / WORLD_W, viewH / WORLD_H))
  return Math.max(1, Math.min(4, z))
}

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

/** 整座岛的地形。t 为毫秒时间，驱动河面亮纹与海面闪光。 */
export function drawTerrain(g: Phaser.GameObjects.Graphics, terrain: string[], t: number): void {
  g.clear()
  // 海面闪光
  const rs = rng(3)
  g.fillStyle(C.spark, 1)
  for (let i = 0; i < 110; i++) {
    const x = Math.floor(rs() * (WORLD_W + 128)) - 64
    const y = Math.floor(rs() * (WORLD_H + 96)) - 40
    const p = Math.floor(rs() * 40)
    if ((Math.floor(t / 300) + p) % 40 < 6) g.fillRect(x, y, 3, 1)
  }
  for (let y = 0; y < MAP_SIZE; y++) {
    for (let x = 0; x < MAP_SIZE; x++) {
      const k = at(terrain, x, y)
      if (k === '~') continue
      const { cx, top } = tileTop(x, y)
      // 岛边缘的土坡厚度
      if (at(terrain, x, y + 1) === '~' || at(terrain, x + 1, y) === '~') {
        g.fillStyle(C.dirt, 1); g.fillRect(cx - 8, top + 4, 16, 4)
        g.fillStyle(C.dirtDark, 1); g.fillRect(cx, top + 4, 8, 4)
      }
      if (k === '=') {
        diamond(g, cx, top, C.river)
        if ((y + Math.floor(t / 400)) % 3 === 0) { g.fillStyle(C.riverLight, 1); g.fillRect(cx - 3, top + 3, 4, 1) }
      } else if (isBeach(terrain, x, y)) {
        diamond(g, cx, top, (x + y) % 2 ? C.beachA : C.beachB)
      } else {
        diamond(g, cx, top, (x + y) % 2 ? C.grassA : C.grassB)
        if ((x * 7 + y * 13) % 5 === 0) { g.fillStyle(C.tuft, 1); g.fillRect(cx - 2, top + 3, 1, 2); g.fillRect(cx + 1, top + 4, 1, 1) }
        if ((x * 3 + y * 5) % 11 === 0) { g.fillStyle(C.flower, 1); g.fillRect(cx + 3, top + 3, 1, 1) }
      }
    }
  }
}
