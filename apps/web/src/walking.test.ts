import { expect, it } from 'vitest'
import type { Building, Kind } from './api'
import { greet, position, Walks } from './walking'

const at = (kind: Kind, x: number, y: number): Building => ({ kind, x, y, name: null })

it('行走中点击，停在原地说话，随后继续走并轮换台词', () => {
  const town = new Walks(['...'], [at('shop', 0, 0)], [])
  const [baker] = town.people
  town.update(300)
  town.update(390)
  expect(position(baker)).toEqual({ x: 1.5, y: 0 })
  greet(baker)
  const first = baker.speech
  expect(first).toContain('面包')
  town.update(2400)
  expect(position(baker).x).toBe(1.5)
  expect(baker.speech).toBe('')
  town.update(390)
  expect(position(baker).x).toBe(2)
  greet(baker)
  expect(baker.speech).not.toBe(first)
})

it('窄道相遇时不抢同一格，停下问好', () => {
  const town = new Walks(['.....'], [at('home', 0, 0), at('shop', 4, 0)], [])
  town.update(500, () => 0)
  const [a, b] = town.people
  expect(a.to.x).toBe(2)
  expect(b.to.x).toBe(3)
  town.update(780, () => 0)
  expect(a.speech).toBe('你好呀！')
  expect(b.wait).toBeGreaterThan(0)
  expect(a.flip).not.toBe(b.flip)
})

it('长时间散步不会上水、穿过建筑或草稿、抢占他人起点和终点', () => {
  const terrain = ['....~...', '....=...', '........', '....=...', '....~...']
  const built = [at('home', 0, 0), at('tree', 2, 1), at('shop', 6, 3)]
  const draft = [at('bench', 3, 2)]
  const town = new Walks(terrain, built, draft)
  let seed = 12
  const random = () => (seed = seed * 16807 % 2147483647) / 2147483647
  for (let i = 0; i < 500; i++) {
    town.update(100, random)
    const taken = new Set([...built, ...draft].map(b => [b.x, b.y].join()))
    for (const w of town.people) {
      for (const p of new Set([w.from, w.to])) {
        const key = [p.x, p.y].join()
        expect(terrain[p.y][p.x]).toBe('.')
        expect(taken.has(key)).toBe(false)
        expect(Math.abs(p.x - w.home.x) + Math.abs(p.y - w.home.y)).toBeLessThanOrEqual(5)
        taken.add(key)
      }
    }
  }
})

it.each([true, false])('出店时根据当时库存决定是否拎袋子，有货 %s', inStock => {
  const town = new Walks(['..'], [at('shop', 0, 0)], [])
  const [w] = town.people
  town.update(2000)
  expect(w.visit?.target.kind).toBe('shop')
  town.inStock = inStock
  town.update(3000)
  expect(w.bag > 0).toBe(inStock)
  town.update(600)
  expect(w.visit).toBeNull()
  expect(w.nextVisit).toBeGreaterThan(0)
  expect(position(w)).toEqual({ x: 1, y: 0 })
})

it('长椅一次只坐一人，离开后其他人可以使用', () => {
  const town = new Walks(['...', '...'], [at('bench', 1, 0), at('home', 0, 0)], [])
  const [first, second] = town.people
  town.update(3000)
  expect([first, second].filter(w => w.visit)).toHaveLength(1)
  for (let i = 0; i < 120 && !second.visit; i++) {
    town.update(100, () => 0.5)
    expect(first.visit && second.visit).toBeFalsy()
  }
  expect(first.visit).toBeNull()
  expect(second.visit?.target.kind).toBe('bench')
})

it('绕过水面走到花箱前，浇水完成后恢复散步', () => {
  const town = new Walks(['....', '.=..', '....'], [at('home', 0, 0), at('planter', 2, 0)], [])
  // 单独测试居民的寻路，移除花箱自带的花艺师。
  town.people.pop()
  town.update(3000)
  const [w] = town.people
  for (let i = 0; i < 80 && w.visit?.elapsed !== 0; i++) town.update(100, () => 0.5)
  expect(w.visit?.target.kind).toBe('planter')
  expect(position(w)).toEqual({ x: 2, y: 1 })
  town.update(4000)
  expect(w.visit).toBeNull()
  town.update(300)
  expect(w.to).not.toEqual(w.from)
})

it('不使用草稿或被水隔开的长椅', () => {
  const town = new Walks(['...~..'], [at('home', 0, 0), at('bench', 4, 0)], [at('planter', 2, 0)])
  town.update(3000)
  expect(town.people[0].visit).toBeNull()
})

it('程序员优先在电脑桌旁出现并工作，其他居民不占用工位', () => {
  const town = new Walks(Array(9).fill('.........'),
    [at('studio', 0, 0), at('desk', 6, 6), at('tree', 5, 6)], [])
  const programmers = town.people.filter(w => w.role === 'programmer')
  expect(programmers).toHaveLength(1)
  const [dev] = programmers
  expect(position(dev)).toEqual({ x: 7, y: 6 })
  for (let i = 0; i < 13; i++) town.update(16)
  expect(dev.visit?.target.kind).toBe('desk')
  expect(dev.visit?.elapsed).toBe(0)
  town.update(6900)
  expect(dev.visit).toBeNull()
  for (let i = 0; i < 100; i++) {
    town.update(100, () => 0.5)
    expect(town.people.find(w => w.role === 'traveler')?.visit).toBeNull()
  }
})

it('键盘一侧被堵住时不会从桌背坐下', () => {
  const town = new Walks(['..~', '...'], [at('desk', 1, 0)], [])
  for (let i = 0; i < 120; i++) {
    town.update(100, () => 0.5)
    expect(town.people[0].visit).toBeNull()
  }
})

it('一笔已结算的居民购买只展示一次取货，即使刚好售罄', () => {
  const town = new Walks(['..'], [at('shop', 0, 0)], [])
  town.pickup = true
  town.update(2000)
  town.update(3000)
  expect(town.people[0].bag).toBeGreaterThan(0)
  expect(town.pickup).toBe(false)
})

it('residents never step onto wonder tiles', () => {
  const terrain = Array(5).fill('.....')
  const wonder = [{ x: 2, y: 0 }, { x: 2, y: 1 }, { x: 2, y: 3 }, { x: 1, y: 2 }, { x: 3, y: 2 }, { x: 1, y: 0 }]
  const town = new Walks(terrain, [at('home', 0, 0), at('shop', 4, 4)], [], wonder)
  const taken = new Set(wonder.map(p => `${p.x},${p.y}`))
  let seed = 5
  const random = () => (seed = seed * 16807 % 2147483647) / 2147483647
  expect(town.people.length).toBeGreaterThan(0)
  for (let i = 0; i < 200; i++) {
    town.update(100, random)
    for (const w of town.people) {
      expect(taken.has(`${w.from.x},${w.from.y}`)).toBe(false)
      expect(taken.has(`${w.to.x},${w.to.y}`)).toBe(false)
    }
  }
})
