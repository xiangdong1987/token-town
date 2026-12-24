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

it('no resident spawns on a wonder tile', () => {
  const free = placeResidents(['...', '...'], [at('shop', 0, 0)], [])
  const spot = free.get('baker')!
  const people = placeResidents(['...', '...'], [at('shop', 0, 0)], [], [spot])
  expect(people.get('baker')).toBeDefined()
  expect(people.get('baker')).not.toMatchObject({ x: spot.x, y: spot.y })
})

it('nobody spawns and nothing hangs when wonders cover all free land', () => {
  const terrain = Array(32).fill('.'.repeat(32))
  const buildings = [at('shop', 0, 0), at('home', 4, 4), at('barn', 9, 9)]
  const covered = terrain.flatMap((row, y) => [...row].map((_, x) => ({ x, y })))
    .filter(p => !buildings.some(b => b.x === p.x && b.y === p.y))
  const started = performance.now()
  expect(placeResidents(terrain, buildings, [], covered).size).toBe(0)
  expect(performance.now() - started).toBeLessThan(1000)
})
