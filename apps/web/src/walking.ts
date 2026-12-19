import type { Building } from './api'
import { placeResidents, type Resident } from './residents'

type Point = { x: number; y: number }
type Venue = Building & { kind: 'shop' | 'bench' | 'planter' | 'desk' | 'fishstall' }
type Visit = { target: Venue; elapsed: number }
export const visitDuration = { shop: 3500, bench: 5500, planter: 3900, desk: 6800, fishstall: 4800 }
export const approachMs = 600

const same = (a: Point, b: Point) => a.x === b.x && a.y === b.y
const distance = (a: Point, b: Point) => Math.abs(a.x - b.x) + Math.abs(a.y - b.y)
const directions = [[1, 0], [0, 1], [-1, 0], [0, -1]]
const lines: Record<Resident, [string, string]> = {
  fisher: ['刚上岸的鲜鱼！', '今天的海风真好。'],
  programmer: ['测试全过啦！', '喝口咖啡再写两行。'],
  resident: ['来我家喝杯茶吧！', '今天的风好舒服！'],
  baker: ['面包刚出炉！', '尝尝蜂蜜松饼？'],
  farmer: ['南瓜又长大啦！', '今年是个丰收年！'],
  florist: ['送你一朵小黄花！', '你喜欢什么花？'],
  clockmaker: ['听见钟声了吗？', '慢慢逛，别着急。'],
  reader: ['读到精彩的地方啦！', '树下真适合读书。'],
  postman: ['有你的明信片！', '下次寄信找我呀！'],
  gardener: ['小苗发新芽啦！', '刚给花浇了水。'],
  traveler: ['这里的夕阳真美！', '一起去看海吗？'],
}

export function walker(role: Resident, start: Point & { flip: boolean }, delay: number) {
  return {
    role, home: start, from: start as Point, to: start as Point, previous: null as Point | null,
    visit: null as Visit | null, nextVisit: role === 'programmer' || role === 'fisher' ? 200 : 1700 + delay, bag: 0, lastVenue: null as Venue | null,
    flip: start.flip, progress: 0, wait: delay, speech: '', talk: 0, visits: 0, cooldown: 0,
  }
}
export type Walker = ReturnType<typeof walker>

export function greet(w: Walker) {
  w.speech = lines[w.role][w.visits++ % 2]
  w.talk = 2400
  w.cooldown = 12000
}

export function position(w: Walker) {
  const x = w.from.x + (w.to.x - w.from.x) * w.progress
  const y = w.from.y + (w.to.y - w.from.y) * w.progress
  return { x, y }
}

export class Walks {
  readonly people: Walker[]
  private blocked: Point[]
  private venues: Venue[]
  inStock = false
  pickup = false

  constructor(private terrain: string[], buildings: Building[], draft: Building[]) {
    this.venues = buildings.filter((b): b is Venue =>
      b.kind === 'shop' || b.kind === 'bench' || b.kind === 'planter' || b.kind === 'desk' || b.kind === 'fishstall')
    this.blocked = [...buildings, ...draft]
    this.people = Array.from(placeResidents(terrain, buildings, draft),
      ([role, start], i) => walker(role, start, 250 + i * 170))
  }

  private free(w: Walker, p: Point) {
    return this.terrain[p.y]?.[p.x] === '.' && distance(p, w.home) <= 5 &&
      !this.blocked.some(b => same(p, b)) &&
      !this.people.some(other => same(p, other.from) || same(p, other.to))
  }

  // 在散步范围内找最短路，只从建筑前方靠近。每走一格重新判断是否被占用。
  private planVisit(w: Walker) {
    const candidates = this.venues.filter(v => (v.kind !== 'desk' || w.role === 'programmer') &&
      (v.kind !== 'fishstall' || w.role === 'fisher') && distance(v, w.home) <= 6 &&
      !this.people.some(other => other !== w && other.visit?.target === v))
    const workplace = w.role === 'programmer' ? 'desk' : w.role === 'fisher' ? 'fishstall' : null
    const preferWork = workplace && w.lastVenue?.kind !== workplace && candidates.some(v => v.kind === workplace)
    const queue = [{ p: w.from, first: w.from }]
    const seen = new Set([w.from.x + ',' + w.from.y])
    let fallback: { target: Venue; first: Point } | undefined
    if (!candidates.length) return undefined
    for (const { p, first } of queue) {
      for (const target of candidates) {
        if (distance(p, target) !== 1 || p.x + p.y <= target.x + target.y) continue
        // 电脑桌的键盘只朝向右下方，不能从显示器背后入座。
        if (target.kind === 'desk' && p.x !== target.x + 1) continue
        if (target === w.visit?.target || (!w.visit && (preferWork ? target.kind === workplace : target !== w.lastVenue))) return { target, first }
        fallback ??= { target, first }
      }
      for (const [dx, dy] of directions) {
        const next = { x: p.x + dx, y: p.y + dy }
        const key = next.x + ',' + next.y
        if (seen.has(key) || !this.free(w, next)) continue
        seen.add(key)
        queue.push({ p: next, first: p === w.from ? next : first })
      }
    }
    return fallback
  }

  private interact(w: Walker, ms: number, random: () => number) {
    if (w.visit && w.visit.elapsed >= 0) {
      const visit = w.visit
      const duration = visitDuration[visit.target.kind]
      const exit = duration - approachMs
      if (visit.target.kind === 'shop' && visit.elapsed < exit && visit.elapsed + ms >= exit) {
        w.bag = this.inStock || this.pickup ? 5500 : 0
        this.pickup = false
      }
      visit.elapsed += ms
      if (visit.elapsed >= duration) {
        w.lastVenue = visit.target
        w.visit = null
        w.nextVisit = 9000 + random() * 8000
        w.previous = null
        w.wait = 250
      }
      return true
    }
    if (w.nextVisit > 0 || !this.venues.length) return false
    const plan = this.planVisit(w)
    if (!plan) {
      w.visit = null
      w.nextVisit = 3000
      return false
    }
    const { target, first } = plan
    const arrived = first === w.from
    w.visit = { target, elapsed: arrived ? 0 : -1 }
    if (arrived) {
      w.flip = target.x < w.from.x
      w.bag = 0
    } else {
      w.to = first
      w.flip = first.x < w.from.x || first.y > w.from.y
    }
    return true
  }

  update(ms: number, random = Math.random) {
    for (const w of this.people) {
      w.cooldown -= ms
      w.nextVisit -= ms
      w.bag = Math.max(0, w.bag - ms)
      if (w.talk > 0) {
        w.talk -= ms
        if (w.talk <= 0) w.speech = ''
        continue
      }
      if (!same(w.from, w.to)) {
        w.progress = Math.min(1, w.progress + ms / 780)
        if (w.progress < 1) continue
        w.previous = w.from
        w.from = w.to
        w.progress = 0
        if (w.visit) continue
        w.wait = random() < 0.3 ? 800 + random() * 1500 : 0
        const friend = this.people.find(p => p !== w && !p.visit && p.cooldown <= 0 &&
          same(p.from, p.to) && distance(w.from, p.from) === 1)
        if (friend && w.cooldown <= 0 && random() < 0.4) {
          w.flip = friend.from.x - w.from.x < friend.from.y - w.from.y
          friend.flip = !w.flip
          w.speech = '你好呀！'
          w.talk = friend.wait = 1400
          w.cooldown = friend.cooldown = 15000
        }
        continue
      }
      if (this.interact(w, ms, random)) continue
      w.wait -= ms
      if (w.wait > 0) continue
      // 起点、终点在整步期间都保留，防止迎面互穿或两人走进同一格。
      const options = directions.map(([dx, dy]) => ({ x: w.from.x + dx, y: w.from.y + dy }))
        .filter(p => this.free(w, p))
      if (!options.length) {
        w.wait = 1000
        continue
      }
      const choices = options.filter(p => !w.previous || !same(p, w.previous))
      w.to = choices.length ? choices[Math.floor(random() * choices.length)] : options[0]
      w.flip = w.to.x - w.from.x < w.to.y - w.from.y
    }
  }
}
