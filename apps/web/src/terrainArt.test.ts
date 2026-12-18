import { describe, expect, it } from 'vitest'
import { isBeach } from './terrainArt'
import { paintBuilding, type Painter } from './buildingArt'

describe('isBeach', () => {
  it('草地邻海为沙滩，河不算', () => {
    expect(isBeach(['~~~', '~..', '~..'], 1, 1)).toBe(true)
    expect(isBeach(['...', '...', '...'], 1, 1)).toBe(false)
    expect(isBeach(['~=~', '~=~', '~~~'], 1, 1)).toBe(false)
  })
})

describe('paintBuilding', () => {
  const kinds = ['home', 'tree', 'shop'] as const

  it('只用矩形，且都落在地块附近', () => {
    const cx = 200
    const top = 100
    for (const kind of kinds) {
      const rects: number[][] = []
      const p: Painter = { fill() {}, rect: (...a) => void rects.push(a) }
      paintBuilding(p, kind, cx, top)
      expect(rects.length).toBeGreaterThan(3)
      for (const [x, y, w, h] of rects) {
        expect(x).toBeGreaterThanOrEqual(cx - 16)
        expect(x + w).toBeLessThanOrEqual(cx + 16)
        expect(y).toBeGreaterThanOrEqual(top - 48)
        expect(y + h).toBeLessThanOrEqual(top + 16)
      }
    }
  })

  it('适配器把透明度减半后，所有填充透明度 ≤ 0.5', () => {
    for (const kind of kinds) {
      const alphas: number[] = []
      const p: Painter = { fill: (_c, a) => void alphas.push(a * 0.5), rect() {} }
      paintBuilding(p, kind, 50, 50)
      expect(alphas.length).toBeGreaterThan(0)
      expect(Math.max(...alphas)).toBeLessThanOrEqual(0.5)
    }
  })
})
