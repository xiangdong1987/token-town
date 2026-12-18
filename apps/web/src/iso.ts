// 等距坐标换算：地块 (x, y) ↔ 画布像素。纯函数，便于测试。

export const MAP_SIZE = 32
export const TILE_W = 32
export const TILE_H = 16
export const ORIGIN_X = (MAP_SIZE * TILE_W) / 2
export const ORIGIN_Y = 40

/** 地块中心点的画布坐标。 */
export function tileToScreen(x: number, y: number): { sx: number; sy: number } {
  return {
    sx: ORIGIN_X + ((x - y) * TILE_W) / 2,
    sy: ORIGIN_Y + ((x + y) * TILE_H) / 2 + TILE_H / 2,
  }
}

/** 画布坐标落在哪个地块；越界返回 null。 */
export function screenToTile(sx: number, sy: number): { x: number; y: number } | null {
  const a = (sx - ORIGIN_X) / (TILE_W / 2)
  const b = (sy - ORIGIN_Y) / (TILE_H / 2)
  const x = Math.floor((a + b) / 2)
  const y = Math.floor((b - a) / 2)
  if (x < 0 || y < 0 || x >= MAP_SIZE || y >= MAP_SIZE) return null
  return { x, y }
}

/** 地块菱形的四个顶点（上、右、下、左）。 */
export function diamond(x: number, y: number): { x: number; y: number }[] {
  const { sx, sy } = tileToScreen(x, y)
  return [
    { x: sx, y: sy - TILE_H / 2 },
    { x: sx + TILE_W / 2, y: sy },
    { x: sx, y: sy + TILE_H / 2 },
    { x: sx - TILE_W / 2, y: sy },
  ]
}
