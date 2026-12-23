import { describe, expect, it } from 'vitest'
import type { Island, Wonder } from './api'
import { blockedTiles, builtWonders, pieceOriginY, wonderAt, wonderLayoutKey, wonderTiles } from './wonders'

const wonder = (over: Partial<Wonder> = {}): Wonder => ({
  id: 7, title: '长城', description: '', model: '', pieces: 2, pieceHeight: 64,
  cells: [[1, 2, 0], [2, 2, 1]], state: 'live', ...over,
})
const island = (wonders?: Wonder[]): Pick<Island, 'wonders'> => ({ wonders })

describe('奇观数据', () => {
  it('wonderTiles 展平格子', () => {
    expect(wonderTiles([wonder(), wonder({ cells: [[5, 6, 0]] })])).toEqual([
      { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 5, y: 6 },
    ])
  })

  it('wonderAt 按格找到所属奇观，找不到返回 undefined', () => {
    const list = [wonder(), wonder({ id: 8, cells: [[5, 6, 0]] })]
    expect(wonderAt(list, 5, 6)?.id).toBe(8)
    expect(wonderAt(list, 2, 2)?.id).toBe(7)
    expect(wonderAt(list, 9, 9)).toBeUndefined()
  })

  it('builtWonders 给出场景要的字段，旧服务端没有 wonders 时为空', () => {
    expect(builtWonders(island([wonder({ state: 'hidden' })]))).toEqual([{
      key: 'wonder-7', pieces: 2, pieceHeight: 64, cells: [[1, 2, 0], [2, 2, 1]],
      state: 'hidden', ghost: false, atlas: '/api/v1/wonders/7/atlas.png',
    }])
    expect(builtWonders(island())).toEqual([])
  })

  it('占格不看状态（回放里已拆除的当时也立在那儿），只有半透明预览不占', () => {
    for (const state of ['live', 'hidden', 'removed'] as const) {
      expect(blockedTiles(builtWonders(island([wonder({ state })])))).toHaveLength(2)
    }
    const [built] = builtWonders(island([wonder()]))
    expect(blockedTiles([{ ...built, ghost: true }])).toEqual([])
    expect(blockedTiles([wonder({ state: 'removed' })])).toHaveLength(2)
  })

  it('wonderLayoutKey 只在格子、状态或岛变了时变化', () => {
    const key = (id: number, w: Wonder) => wonderLayoutKey(id, builtWonders(island([w])))
    const before = key(1, wonder())
    expect(key(1, wonder())).toBe(before)
    expect(key(1, wonder({ cells: [[1, 2, 0], [3, 2, 1]] }))).not.toBe(before)
    expect(key(1, wonder({ state: 'hidden' }))).not.toBe(before)
    expect(key(2, wonder())).not.toBe(before)
  })

  it('pieceOriginY 让 (16, pieceHeight - 8) 对准格中心', () => {
    expect(pieceOriginY(96)).toBe(88 / 96)
  })
})
