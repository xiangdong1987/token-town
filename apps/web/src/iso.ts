// 等距坐标换算：地块 (x, y) ↔ 画布像素。纯函数，便于测试。

export const MAP_SIZE = 32
export const TILE_W = 32
export const TILE_H = 16
export const ORIGIN_X = (MAP_SIZE * TILE_W) / 2
/** 顶部留白：96 像素高的奇观块从格中心往上占 88 像素，放在格 (0,0) 也不能被镜头边界裁掉。 */
export const ORIGIN_Y = 80
/** 世界（画布）尺寸：地图菱形外加顶部高图余量与底部土坡。 */
export const WORLD_W = MAP_SIZE * TILE_W
export const WORLD_H = MAP_SIZE * TILE_H + 96

/** 没有可对准的商店时，镜头停在这个高度：地图菱形中心略偏下。 */
export const FOCUS_Y = ORIGIN_Y + (MAP_SIZE * TILE_H) / 2 + 8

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

export interface ViewCam {
  scrollX: number
  scrollY: number
  zoom: number
  width: number
  height: number
}

/** 视口像素 → 地块，用 Phaser 相机的映射（绕视口中心缩放）。 */
export function viewToTile(px: number, py: number, cam: ViewCam): { x: number; y: number } | null {
  const wx = cam.scrollX + cam.width / 2 + (px - cam.width / 2) / cam.zoom
  const wy = cam.scrollY + cam.height / 2 + (py - cam.height / 2) / cam.zoom
  return screenToTile(wx, wy)
}

/** 缩放档位：整数倍，岛的陆地范围 896×480 尽量放进视口，限制在 2~4。 */
export function pickZoom(viewW: number, viewH: number): number {
  const z = Math.floor(Math.min(viewW / 896, viewH / 480))
  return Math.max(2, Math.min(4, z))
}
