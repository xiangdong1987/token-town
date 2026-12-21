import { describe, expect, it } from 'vitest'
import { FADE, approach, groundTiles, puddles, ripple, targets } from './groundWeather'

// 8×8 的小岛：四周是海，中间一条河，(3,3) 铺了石头。
const terrain = [
  '~~~~~~~~',
  '~......~',
  '~......~',
  '~..=...~',
  '~..=...~',
  '~......~',
  '~......~',
  '~~~~~~~~',
].concat(Array.from({ length: 24 }, () => '~'.repeat(32))).map((r) => r.padEnd(32, '~'))
const paving = { '4,3': 'stone' as const }

describe('天气落到地面', () => {
  it('陆地按表面分类：河、铺装、沙滩、草地；海不算', () => {
    const tiles = groundTiles(terrain, paving)
    const kind = (x: number, y: number) => tiles.find((t) => t.x === x && t.y === y)?.kind
    expect(kind(3, 3)).toBe('river')
    expect(kind(4, 3)).toBe('paved')
    expect(kind(1, 1)).toBe('beach')
    expect(kind(4, 4)).toBe('grass')
    expect(kind(0, 0)).toBeUndefined()
    expect(tiles).toHaveLength(36)
  })

  it('水坑位置固定，不落在沙滩、河和建筑上', () => {
    const big = Array.from({ length: 32 }, (_, y) =>
      Array.from({ length: 32 }, (_, x) => (x === 0 || y === 0 || x === 31 || y === 31 ? '~' : x === 10 ? '=' : '.')).join(''))
    const first = puddles(big, undefined, [])
    expect(puddles(big, undefined, [])).toEqual(first)
    // 大约七分之一的草地
    expect(first.length).toBeGreaterThan(60)
    expect(first.length).toBeLessThan(220)
    for (const p of first) {
      expect(big[p.y][p.x]).toBe('.')
      expect(p.x === 1 || p.y === 1 || p.x === 30 || p.y === 30).toBe(false)
      expect(Math.abs(p.dx)).toBeLessThanOrEqual(3)
      expect(Math.abs(p.dy)).toBeLessThanOrEqual(1)
    }
    const blocked = first.slice(0, 5)
    const rest = puddles(big, undefined, blocked)
    expect(rest).toHaveLength(first.length - 5)
    expect(rest.some((p) => blocked.some((b) => b.x === p.x && b.y === p.y))).toBe(false)
  })

  it('积雪慢慢落满、慢慢化掉，不越过 0 和 1', () => {
    expect(approach(0, true, FADE.snow.rise / 2, FADE.snow)).toBeCloseTo(0.5)
    expect(approach(0.9, true, FADE.snow.rise, FADE.snow)).toBe(1)
    expect(approach(1, false, FADE.snow.fall / 4, FADE.snow)).toBeCloseTo(0.75)
    expect(approach(0.1, false, FADE.snow.fall, FADE.snow)).toBe(0)
  })

  it('只有下雪积雪、只有下雨积水', () => {
    expect(targets('snow')).toEqual({ snow: true, rain: false })
    expect(targets('rain')).toEqual({ snow: false, rain: true })
    expect(targets('sun')).toEqual({ snow: false, rain: false })
    expect(targets('cloud')).toEqual({ snow: false, rain: false })
  })

  it('涟漪从中心散开并变淡，然后停一会儿', () => {
    expect(ripple(0, 0)).toEqual({ r: 1, alpha: 1 })
    const late = ripple(800, 0)!
    expect(late.r).toBeGreaterThan(3)
    expect(late.alpha).toBeLessThan(0.2)
    expect(ripple(1200, 0)).toBeNull()
    expect(ripple(1700, 0)).toEqual({ r: 1, alpha: 1 })
  })
})
