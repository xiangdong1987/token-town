import { expect, it } from 'vitest'
import type { Building } from './api'
import { moorings } from './harbor'
import { Walks } from './walking'

const stall: Building = { kind: 'fishstall', x: 5, y: 1, name: null }
const harbor = ['...........', '...........', '...........', ...Array(5).fill('~~~~~~~~~~~')]

it('海船留出净空，不出现在河道、狭窄海湾或没有港口的岛', () => {
  expect(moorings(harbor, [])).toEqual([])
  expect(moorings(Array(8).fill('==========='), [stall])).toEqual([])
  expect(moorings(harbor.slice(0, 5), [stall])).toEqual([])
  const boats = moorings(harbor, [stall])
  expect(boats).toHaveLength(2)
  expect(Math.abs(boats[0].sx - boats[1].sx)).toBeGreaterThanOrEqual(55)
})

it('渔夫优先在鱼摊工作，完成后离开，草稿不会触发互动', () => {
  const hut: Building = { ...stall, kind: 'boathouse', x: 1 }
  const town = new Walks(harbor, [hut, stall], [])
  expect(town.people.map(w => w.role)).toEqual(['fisher'])
  town.update(220)
  expect(town.people[0].visit?.target).toEqual(stall)
  town.update(4900)
  expect(town.people[0].visit).toBeNull()
  const draft = new Walks(harbor, [hut], [stall])
  draft.update(220)
  expect(draft.people[0].visit).toBeNull()
})
