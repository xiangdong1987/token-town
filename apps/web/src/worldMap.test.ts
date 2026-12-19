import { describe, expect, it } from 'vitest'
import type { IslandSummary } from './api'
import { PAGE_SIZE, TALL, WIDE, matches, pageOf, pickLayout } from './worldMap'

const isle = (id: number, extra: Partial<IslandSummary> = {}): IslandSummary => ({
  id,
  ownerNickname: `p${id}`,
  shopName: null,
  townName: null,
  buildings: 0,
  listing: null,
  ...extra,
})

describe('paging and layout', () => {
  it('opens on the page holding the current island, 7 per page', () => {
    const list = Array.from({ length: 20 }, (_, i) => isle(i + 1))
    expect(PAGE_SIZE).toBe(7)
    expect(pageOf(list, 7)).toBe(0)
    expect(pageOf(list, 8)).toBe(1)
    expect(pageOf(list, 20)).toBe(2)
    expect(pageOf(list, 999)).toBe(0)
    expect(pageOf(list, null)).toBe(0)
  })

  it('has a slot for every island on a page, spaced apart and inside the page', () => {
    for (const l of [WIDE, TALL]) {
      expect(l.slots).toHaveLength(PAGE_SIZE)
      for (const a of l.slots) {
        expect(a.x > 150 && a.x < l.w - 150 && a.y > 150 && a.y < l.h - 120).toBe(true)
        // 岛的贴图最宽约 380、最高约 300：左右或上下至少错开这么多才不会叠在一起
        for (const b of l.slots) if (a !== b) expect(Math.abs(a.x - b.x) >= 390 || Math.abs(a.y - b.y) >= 320).toBe(true)
      }
      for (const [a, b] of l.routes) expect(a !== b && a < PAGE_SIZE && b < PAGE_SIZE).toBe(true)
    }
  })

  it('uses the tall layout on phones', () => {
    expect(pickLayout(1280, 800)).toBe(WIDE)
    expect(pickLayout(375, 812)).toBe(TALL)
  })
})

describe('matches', () => {
  const coffee = isle(1, {
    townName: 'Dawn',
    shopName: '晨光咖啡',
    listing: { name: '橘猫拿铁', icon: 'coffee', price: 5, stock: 0 },
  })
  const bare = isle(2)

  it('filters by shop and stock', () => {
    expect(matches(coffee, 'shop', '')).toBe(true)
    expect(matches(bare, 'shop', '')).toBe(false)
    expect(matches(coffee, 'stock', '')).toBe(false)
    expect(matches({ ...coffee, listing: { ...coffee.listing!, stock: 2 } }, 'stock', '')).toBe(true)
  })

  it('searches names case-insensitively', () => {
    expect(matches(coffee, 'all', 'dawn')).toBe(true)
    expect(matches(coffee, 'all', '拿铁')).toBe(true)
    expect(matches(coffee, 'all', 'p1')).toBe(true)
    expect(matches(bare, 'all', '咖啡')).toBe(false)
  })
})
