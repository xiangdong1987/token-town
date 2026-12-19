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
