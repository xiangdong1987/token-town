// 大世界地图的分页、摆放与筛选（纯函数，便于测试）。
import type { IslandSummary } from './api'

export type Filter = 'all' | 'shop' | 'stock'

/** 每页 7 座岛。 */
export const PAGE_SIZE = 7

export interface Layout {
  /** 这一页的世界范围（世界像素）。 */
  w: number
  h: number
  /** 7 个岛位的中心。 */
  slots: { x: number; y: number }[]
  /** 岛位之间的航线（岛位下标）。 */
  routes: [number, number][]
}

/** 宽屏：三座在上、四座在下，错落摆放。 */
export const WIDE: Layout = {
  w: 1680,
  h: 1024,
  slots: [
    { x: 260, y: 345 }, { x: 830, y: 335 }, { x: 1400, y: 355 },
    { x: 215, y: 705 }, { x: 635, y: 670 }, { x: 1055, y: 715 }, { x: 1470, y: 700 },
  ],
  routes: [[0, 1], [1, 2], [0, 3], [0, 4], [1, 4], [3, 4], [4, 5], [2, 5], [5, 6], [2, 6]],
}

/** 窄屏（手机竖屏）：两列交错往下排。 */
export const TALL: Layout = {
  w: 820,
  h: 1560,
  slots: [
    { x: 215, y: 250 }, { x: 610, y: 330 }, { x: 205, y: 610 }, { x: 615, y: 700 },
    { x: 210, y: 980 }, { x: 610, y: 1070 }, { x: 400, y: 1400 },
  ],
  routes: [[0, 1], [0, 2], [1, 3], [2, 3], [2, 4], [3, 5], [4, 5], [4, 6], [5, 6]],
}

export function pickLayout(viewW: number, viewH: number): Layout {
  return viewW < 860 || viewW < viewH * 0.8 ? TALL : WIDE
}

/** 第一次打开时停在哪一页：正在看的岛所在页，没有则第一页。 */
export function pageOf(list: IslandSummary[], id: number | null, size = PAGE_SIZE): number {
  const i = id == null ? -1 : list.findIndex((s) => s.id === id)
  return i < 0 ? 0 : Math.floor(i / size)
}

/** 岛是否符合筛选与搜索（岛名、岛主、店名、商品名，不分大小写）。 */
export function matches(s: IslandSummary, filter: Filter, query: string): boolean {
  if (filter === 'shop' && s.shopName == null) return false
  if (filter === 'stock' && !((s.listing?.stock ?? 0) > 0)) return false
  const q = query.trim().toLowerCase()
  if (!q) return true
  return [s.townName, s.ownerNickname, s.shopName, s.listing?.name].some((v) => v?.toLowerCase().includes(q))
}
