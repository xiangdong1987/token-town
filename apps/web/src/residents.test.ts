import { expect, it } from 'vitest'
import type { Building, Kind } from './api'
import { placeResidents } from './residents'

const at = (kind: Kind, x: number, y: number): Building => ({ kind, x, y, name: null })

it('居民避开水、已建建筑和草稿，不为草稿生成角色', () => {
  const people = placeResidents(['..~', '~..'], [at('shop', 0, 0), at('home', 1, 0)], [at('lamp', 2, 1)])
  expect([...people]).toEqual([['baker', { x: 1, y: 1, flip: false }]])
})

it('同一职业只出现一次，且居民不重叠', () => {
  const people = placeResidents(['...', '...', '...'], [at('barn', 0, 0), at('windmill', 2, 0), at('bench', 1, 1)], [])
  expect([...people.keys()]).toEqual(['farmer', 'reader'])
  expect(new Set([...people.values()].map(p => [p.x, p.y].join(','))).size).toBe(2)
})
