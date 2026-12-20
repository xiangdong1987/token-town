import { SPRITE_KINDS } from './sprites'
import { describe, expect, it } from 'vitest'
import { hasFlower, hasTuft, isBeach, shoreRing } from './terrainArt'
import { paintBuilding, type Painter } from './buildingArt'

describe('isBeach', () => {
  it('草地邻海为沙滩，河不算', () => {
    expect(isBeach(['~~~', '~..', '~..'], 1, 1)).toBe(true)
    expect(isBeach(['...', '...', '...'], 1, 1)).toBe(false)
    expect(isBeach(['~=~', '~=~', '~~~'], 1, 1)).toBe(false)
  })
})

describe('shoreRing', () => {
  // 一格陆地在 (3,3)，四周全是海
  const terrain = ['~~~~~~~', '~~~~~~~', '~~~~~~~', '~~~.~~~', '~~~~~~~', '~~~~~~~', '~~~~~~~']

  it('贴着陆地的海面是第一圈浅水，斜角也算', () => {
    expect(shoreRing(terrain, 2, 3)).toBe(1)
    expect(shoreRing(terrain, 4, 4)).toBe(1)
  })

  it('再往外一格是第二圈', () => {
    expect(shoreRing(terrain, 1, 3)).toBe(2)
    expect(shoreRing(terrain, 5, 5)).toBe(2)
    expect(shoreRing(terrain, 3, 5)).toBe(2)
  })

  it('更远的是深海，陆地自己不算', () => {
    expect(shoreRing(terrain, 0, 3)).toBe(0)
    expect(shoreRing(terrain, 6, 6)).toBe(0)
    expect(shoreRing(terrain, 3, 3)).toBe(0)
  })

  it('地图边界外面也是海：贴着边的陆地外面照样有浅水', () => {
    // 陆地在最左上角 (0,0)
    const corner = ['.~~', '~~~', '~~~']
    expect(shoreRing(corner, -1, 0)).toBe(1)
    expect(shoreRing(corner, -1, -1)).toBe(1)
    expect(shoreRing(corner, -2, 0)).toBe(2)
    expect(shoreRing(corner, -3, 0)).toBe(0)
  })

  it('河也算岸', () => {
    expect(shoreRing(['~~~', '~=~', '~~~'], 0, 0)).toBe(1)
  })
})

describe('paintBuilding', () => {
  const kinds = SPRITE_KINDS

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

describe('草丛与小花分布', () => {
  it('零散分布，不在同一屏幕竖列（x − y 相同）上排成条纹', () => {
    const tufts = new Map<number, number>()
    let tuftCount = 0
    let flowerCount = 0
    for (let y = 0; y < 32; y++) {
      for (let x = 0; x < 32; x++) {
        if (hasTuft(x, y)) {
          tuftCount++
          tufts.set(x - y, (tufts.get(x - y) ?? 0) + 1)
        }
        if (hasFlower(x, y)) flowerCount++
      }
    }
    expect(Math.max(...tufts.values())).toBeLessThanOrEqual(12)
    // 约 1/5 与 1/11
    expect(tuftCount).toBeGreaterThan(1024 / 5 - 40)
    expect(tuftCount).toBeLessThan(1024 / 5 + 40)
    expect(flowerCount).toBeGreaterThan(1024 / 11 - 30)
    expect(flowerCount).toBeLessThan(1024 / 11 + 30)
  })
})
