import { describe, expect, it } from 'vitest'
import { fitZoom, isBeach } from './terrainArt'
import { paintBuilding, type Painter } from './buildingArt'

describe('fitZoom', () => {
  it('取能放下整座岛的最大整数倍，1~4', () => {
    expect(fitZoom(1280, 800)).toBe(2)
    expect(fitZoom(1920, 1080)).toBe(3)
    expect(fitZoom(375, 600)).toBe(1)
    expect(fitZoom(5000, 5000)).toBe(4)
  })
})

describe('isBeach', () => {
  it('草地邻海为沙滩，河不算', () => {
    expect(isBeach(['~~~', '~..', '~..'], 1, 1)).toBe(true)
    expect(isBeach(['...', '...', '...'], 1, 1)).toBe(false)
    expect(isBeach(['~=~', '~=~', '~~~'], 1, 1)).toBe(false)
  })
})

describe('paintBuilding', () => {
  it('三种建筑都只用矩形绘制', () => {
    for (const kind of ['home', 'tree', 'shop'] as const) {
      const rects: number[][] = []
      const p: Painter = { fill() {}, rect: (...a) => void rects.push(a) }
      paintBuilding(p, kind, 100, 50)
      expect(rects.length).toBeGreaterThan(3)
    }
  })
})
