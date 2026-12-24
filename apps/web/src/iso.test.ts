import { describe, expect, it } from 'vitest'
import { MAP_SIZE, TILE_H, WORLD_H, pickZoom, screenToTile, tileToScreen, viewToTile } from './iso'

describe('等距坐标', () => {
  it('每个地块中心都换算回同一地块', () => {
    for (let y = 0; y < MAP_SIZE; y++) {
      for (let x = 0; x < MAP_SIZE; x++) {
        const { sx, sy } = tileToScreen(x, y)
        expect(screenToTile(sx, sy)).toEqual({ x, y })
      }
    }
  })

  it('a 96px piece on tile (0,0) stays inside the world', () => {
    expect(tileToScreen(0, 0).sy - 88).toBeGreaterThanOrEqual(0)
    expect(tileToScreen(MAP_SIZE - 1, MAP_SIZE - 1).sy + TILE_H / 2).toBeLessThanOrEqual(WORLD_H)
  })

  it('地图外返回 null', () => {
    expect(screenToTile(0, 0)).toBeNull()
    const { sx, sy } = tileToScreen(31, 31)
    expect(screenToTile(sx, sy + 20)).toBeNull()
  })
})

describe('视口换算（缩放 + 平移）', () => {
  const view = (zoom: number, scrollX: number, scrollY: number) => ({ scrollX, scrollY, zoom, width: 1280, height: 800 })
  // 与 viewToTile 互逆：世界点 → 视口像素
  const project = (wx: number, wy: number, c: ReturnType<typeof view>) => ({
    px: c.width / 2 + (wx - c.scrollX - c.width / 2) * c.zoom,
    py: c.height / 2 + (wy - c.scrollY - c.height / 2) * c.zoom,
  })

  it('缩放 2、3，不同平移下，地块中心点回同一地块', () => {
    for (const [zoom, sx, sy] of [[2, 300, 100], [2, 450, 220], [3, 380, 150], [3, 500, 260]]) {
      const c = view(zoom, sx, sy)
      for (const [x, y] of [[10, 12], [16, 16], [20, 8], [8, 20]]) {
        const t = tileToScreen(x, y)
        const { px, py } = project(t.sx, t.sy, c)
        expect(viewToTile(px, py, c)).toEqual({ x, y })
      }
    }
  })

  it('地图外返回 null', () => {
    expect(viewToTile(1275, 5, view(2, 0, 0))).toBeNull()
  })
})

describe('pickZoom', () => {
  it('整数倍，限制在 2~4', () => {
    expect(pickZoom(1280, 800)).toBe(2)
    expect(pickZoom(3840, 2160)).toBe(4)
    expect(pickZoom(375, 600)).toBe(2)
    expect(pickZoom(2700, 1500)).toBe(3)
  })
})
