import { expect, it } from 'vitest'
import type { Island } from './api'
import { previewDesign } from './design'
import { describeEvent, replayNodes } from './events'

const island = {
  terrain: ['.=..'],
  buildings: [{ kind: 'tree', x: 4, y: 7, name: null }],
  tones: { '4,7': 'mint' }, paving: { '4,7': 'brick' },
} satisfies Pick<Island, 'buildings' | 'paving' | 'tones' | 'terrain'>

it('搬迁时颜色跟随建筑，地砖留在原地，预览不修改存档', () => {
  const view = previewDesign(island, { type: 'move', x: 4, y: 7, to: [8, 9] })
  expect(view.tones).toEqual({ '8,9': 'mint' })
  expect(view.paving).toEqual({ '4,7': 'brick' })
  expect(view.buildings[0]).toMatchObject({ x: 8, y: 9 })
  expect(island.buildings[0].x).toBe(4)
  expect(island.tones).toEqual({ '4,7': 'mint' })
})
it('拆除清除配色，批量铺路保留原来未选中的地砖', () => {
  const empty = previewDesign(island, { type: 'remove', x: 4, y: 7 })
  expect(empty.buildings).toEqual([])
  expect(empty.tones).toEqual({})
  const view = previewDesign(island, { type: 'pave', tiles: [[2, 1], [3, 1]], surface: 'wood' })
  expect(view.paving).toEqual({ '4,7': 'brick', '2,1': 'wood', '3,1': 'wood' })
  expect(island.paving).toEqual({ '4,7': 'brick' })
})
it('改名进入岛史和回放节点', () => {
  const payload = { type: 'redesigned', edit: { type: 'rename', target: 'town', name: '秋港镇' } } as const
  expect(describeEvent(payload)).toBe('小镇改名为「秋港镇」')
  expect(replayNodes([{ seq: 4, actor: 'a', occurredAt: '', payload }])).toEqual([{ seq: 4, label: '小镇改名为「秋港镇」后' }])
})

it('一次预览填河与挖河，清除水下铺装且保留原始地形', () => {
  const view = previewDesign({ ...island, paving: { '0,0': 'stone' } }, { type: 'river', tiles: [[0, 0], [1, 0]] })
  expect(view.terrain).toEqual(['=...'])
  expect(view.paving).toEqual({})
  expect(island.terrain).toEqual(['.=..'])
})

it('move onto a wonder tile and river under a wonder are refused', () => {
  const wonder = {
    id: 1, title: '长城', description: '', model: '', pieces: 1, pieceHeight: 48,
    cells: [[1, 0, 0]] as [number, number, number][], state: 'hidden' as const,
  }
  const before = { ...island, wonders: [wonder] }
  const moved = previewDesign(before, { type: 'move', x: 4, y: 7, to: [1, 0] })
  expect(moved.buildings).toEqual(island.buildings)
  expect(moved.tones).toEqual(island.tones)
  const dug = previewDesign({ ...before, paving: { '0,0': 'stone' } }, { type: 'river', tiles: [[0, 0], [1, 0]] })
  expect(dug.terrain).toEqual(island.terrain)
  expect(dug.paving).toEqual({ '0,0': 'stone' })
  // 回放里已拆除的奇观当时也占着格
  const past = previewDesign({ ...island, wonders: [{ ...wonder, state: 'removed' as const }] }, { type: 'river', tiles: [[1, 0]] })
  expect(past.terrain).toEqual(island.terrain)
})
