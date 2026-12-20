import { describe, expect, it } from 'vitest'
// 画图集的脚本和图集本身：只在测试里读，用来核对帧号没有对错
import spriteScript from '../../../assets/scenery-sprites.py?raw'
import atlasUrl from '../public/assets/scenery/scenery.png?inline'
import { tileToScreen } from './iso'
import {
  type Ground,
  type SceneryItem,
  type SceneryName,
  type SceneryView,
  BUTTERFLY_FRAMES,
  CRAB_FRAMES,
  CRAB_RANGE,
  FISH_FRAME,
  FISH_JUMP_MS,
  FRAME,
  butterflyHosts,
  crabWalk,
  fishJump,
  fishSpots,
  flutter,
  scatter,
} from './scenery'

/** 32×32 的圆岛：中间一条竖着的河。 */
function island(river = true): string[] {
  return Array.from({ length: 32 }, (_, y) =>
    Array.from({ length: 32 }, (_, x) => {
      if ((x - 16) ** 2 + (y - 16) ** 2 >= 121) return '~'
      return river && x === 16 && y > 12 && y < 20 ? '=' : '.'
    }).join(''),
  )
}

const view = (over: Partial<SceneryView> = {}): SceneryView => ({ terrain: island(), occupied: [], ...over })
const at = (items: SceneryItem[], x: number, y: number) => items.filter((i) => i.x === x && i.y === y)
const key = (i: SceneryItem) => `${i.x},${i.y}`

const ALLOWED: Record<Ground, SceneryName[]> = {
  grass: ['daisy', 'pink', 'buttercup', 'bluebell', 'poppy', 'tallGrass', 'leaves', 'fern', 'pebbles', 'rock', 'bush', 'berryBush', 'stump'],
  beach: ['shell', 'starfish', 'driftwood', 'crab'],
  sand: ['cactus', 'dryBush', 'desertStones'],
  river: ['lily', 'lilyFlower'],
  sea: ['seaRock', 'seaRockSmall'],
}

describe('scatter', () => {
  it('同一座岛每次算出来都一样', () => {
    const items = scatter(view(), 1)
    expect(items.length).toBeGreaterThan(20)
    expect(scatter(view(), 1)).toEqual(items)
  })

  it('不同的岛点缀不一样', () => {
    expect(scatter(view(), 1)).not.toEqual(scatter(view(), 2))
  })

  it('每格最多一件', () => {
    const items = scatter(view(), 7)
    expect(items.length).toBeGreaterThan(20)
    expect(new Set(items.map(key)).size).toBe(items.length)
  })

  it('各种地面只放自己那一组素材', () => {
    const v = view()
    for (const seed of [1, 2, 3]) {
      expect(scatter(v, seed).length).toBeGreaterThan(20)
      for (const i of scatter(v, seed)) {
        expect(ALLOWED[i.ground], `${i.name} @ ${key(i)}`).toContain(i.name)
        const tile = v.terrain[i.y][i.x]
        expect(tile).toBe(i.ground === 'sea' ? '~' : i.ground === 'river' ? '=' : '.')
      }
    }
  })

  it('草地、沙滩、河面、海面都有点缀', () => {
    const grounds = new Set([1, 2, 3, 4].flatMap((seed) => scatter(view(), seed).map((i) => i.ground)))
    expect([...grounds].sort()).toEqual(['beach', 'grass', 'river', 'sea'])
  })

  it('挨着海的陆地算沙滩，不长草地上的东西', () => {
    const v = view()
    expect(scatter(v, 5).some((i) => i.ground === 'beach')).toBe(true)
    for (const i of scatter(v, 5)) {
      if (i.ground === 'sea' || i.ground === 'river') continue
      const shore = [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dy]) => (v.terrain[i.y + dy]?.[i.x + dx] ?? '~') === '~')
      expect(i.ground, key(i)).toBe(shore ? 'beach' : 'grass')
    }
  })

  it('有建筑的地块不放，别的地块原样不动', () => {
    const before = scatter(view(), 3)
    const taken = before.find((i) => i.ground === 'grass')!
    const after = scatter(view({ occupied: [{ x: taken.x, y: taken.y }] }), 3)
    expect(at(after, taken.x, taken.y)).toEqual([])
    expect(after).toEqual(before.filter((i) => i !== taken))
  })

  it('铺了石板、红砖、木板的地块不放', () => {
    const before = scatter(view(), 3)
    const grass = before.filter((i) => i.ground === 'grass').slice(0, 3)
    const paving = { [key(grass[0])]: 'stone', [key(grass[1])]: 'brick', [key(grass[2])]: 'wood' } as const
    const after = scatter(view({ paving }), 3)
    for (const g of grass) expect(at(after, g.x, g.y)).toEqual([])
    expect(after).toEqual(before.filter((i) => !grass.includes(i)))
  })

  it('恢复成草地（natural）的地块照常放', () => {
    const before = scatter(view(), 3)
    const g = before.find((i) => i.ground === 'grass')!
    expect(scatter(view({ paving: { [key(g)]: 'natural' } }), 3)).toEqual(before)
  })

  it('铺成沙地的地块长沙漠那一组', () => {
    const terrain = island(false)
    const paving: Record<string, 'sand'> = {}
    for (let y = 12; y <= 20; y++) for (let x = 12; x <= 20; x++) paving[`${x},${y}`] = 'sand'
    const items = scatter({ terrain, occupied: [], paving }, 11).filter((i) => paving[key(i)])
    expect(items.length).toBeGreaterThan(3)
    for (const i of items) {
      expect(i.ground).toBe('sand')
      expect(ALLOWED.sand).toContain(i.name)
    }
  })

  it('礁石只在离岸两到三格的海面上', () => {
    const v = view()
    const land = (x: number, y: number) => (v.terrain[y]?.[x] ?? '~') !== '~'
    const rocks = [1, 2, 3, 4, 5].flatMap((seed) => scatter(v, seed).filter((i) => i.ground === 'sea'))
    expect(rocks.length).toBeGreaterThan(0)
    for (const r of rocks) {
      let nearest = 99
      for (let dy = -4; dy <= 4; dy++) {
        for (let dx = -4; dx <= 4; dx++) if (land(r.x + dx, r.y + dy)) nearest = Math.min(nearest, Math.max(Math.abs(dx), Math.abs(dy)))
      }
      expect(nearest, key(r)).toBeGreaterThanOrEqual(2)
      expect(nearest, key(r)).toBeLessThanOrEqual(3)
    }
  })

  it('礁石避开船停的地方', () => {
    const rocks = scatter(view(), 2).filter((i) => i.ground === 'sea')
    const rock = rocks[0]
    const boat = tileToScreen(rock.x, rock.y)
    const after = scatter(view({ avoid: [{ sx: boat.sx + 10, sy: boat.sy - 6 }] }), 2)
    expect(at(after, rock.x, rock.y)).toEqual([])
    // 陆地上的不受影响
    expect(after.filter((i) => i.ground !== 'sea')).toEqual(scatter(view(), 2).filter((i) => i.ground !== 'sea'))
  })

  it('草地上的密度不稀也不挤（5%–25%）', () => {
    const v = view({ terrain: island(false) })
    let grassTiles = 0
    for (let y = 0; y < 32; y++) {
      for (let x = 0; x < 32; x++) {
        if (v.terrain[y][x] !== '.') continue
        const shore = [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dy]) => (v.terrain[y + dy]?.[x + dx] ?? '~') === '~')
        if (!shore) grassTiles++
      }
    }
    for (const seed of [1, 2, 3, 4, 5, 6, 7, 8]) {
      const n = scatter(v, seed).filter((i) => i.ground === 'grass').length
      expect(n / grassTiles, `seed ${seed}`).toBeGreaterThan(0.05)
      expect(n / grassTiles, `seed ${seed}`).toBeLessThan(0.25)
    }
  })

  it('花成片出现：大多数花长在同一个 4×4 区块里有三朵以上的地方', () => {
    // 如果是均匀撒的，同样多的花落进三十来个区块，绝大多数区块只有一两朵
    for (const seed of [1, 2, 3, 4, 5, 6]) {
      const flowers = scatter(view({ terrain: island(false) }), seed).filter((i) => ['daisy', 'pink', 'buttercup', 'bluebell', 'poppy'].includes(i.name))
      const blocks = new Map<string, number>()
      for (const f of flowers) blocks.set(`${f.x >> 2},${f.y >> 2}`, (blocks.get(`${f.x >> 2},${f.y >> 2}`) ?? 0) + 1)
      const inPatches = flowers.filter((f) => (blocks.get(`${f.x >> 2},${f.y >> 2}`) ?? 0) >= 3).length
      expect(flowers.length, `seed ${seed}`).toBeGreaterThanOrEqual(8)
      expect(inPatches / flowers.length, `seed ${seed}`).toBeGreaterThan(0.6)
    }
  })

  it('偏移不超出地块中间的一小块', () => {
    const items = scatter(view(), 9)
    expect(new Set(items.map((i) => i.dx)).size).toBeGreaterThan(5)
    for (const i of items) {
      expect(Math.abs(i.dx)).toBeLessThanOrEqual(6)
      expect(Math.abs(i.dy)).toBeLessThanOrEqual(2)
      expect(Number.isInteger(i.dx) && Number.isInteger(i.dy)).toBe(true)
    }
  })

  it('没有地形时不报错', () => {
    expect(scatter({ terrain: [], occupied: [] }, 1)).toEqual([])
  })
})

describe('butterflyHosts', () => {
  it('最多三只，只停在花上', () => {
    const items = scatter(view({ terrain: island(false) }), 4)
    const hosts = butterflyHosts(items, 4)
    expect(hosts.length).toBe(3)
    for (const h of hosts) expect(['daisy', 'pink', 'buttercup', 'bluebell', 'poppy']).toContain(h.name)
    expect(butterflyHosts(items, 4)).toEqual(hosts)
  })

  it('没有花就没有蝴蝶', () => {
    expect(butterflyHosts([{ x: 1, y: 1, name: 'rock', ground: 'grass', dx: 0, dy: 0, flip: false }], 1)).toEqual([])
  })
})

describe('flutter', () => {
  it('绕着花飞，不飞远也不落地', () => {
    for (let t = 0; t < 20000; t += 37) {
      const p = flutter(t, 3)
      expect(Math.abs(p.dx)).toBeLessThanOrEqual(12)
      expect(p.dy).toBeLessThanOrEqual(-4)
      expect(p.dy).toBeGreaterThanOrEqual(-18)
    }
  })

  it('翅膀一开一合', () => {
    const frames = new Set<number>()
    for (let t = 0; t < 1000; t += 20) frames.add(flutter(t, 0).frame)
    expect([...frames].sort()).toEqual([0, 1])
  })

  it('不同的蝴蝶不同步', () => {
    expect(flutter(500, 1)).not.toEqual(flutter(500, 2))
  })
})

describe('crabWalk', () => {
  it('只在原地左右挪几步', () => {
    for (let t = 0; t < 30000; t += 53) expect(Math.abs(crabWalk(t, 5).dx)).toBeLessThanOrEqual(CRAB_RANGE)
  })

  it('走的时候两条腿轮流迈，停下来就不动', () => {
    const walking = new Set<number>()
    const resting = new Set<number>()
    let steps = 0
    for (let t = 0; t < 30000; t += 50) {
      const a = crabWalk(t, 5)
      const b = crabWalk(t + 50, 5)
      // 相邻两次采样位置变了，就是在走
      if (a.dx !== b.dx) {
        steps++
        walking.add(a.frame)
      } else if (Math.abs(a.dx) === CRAB_RANGE && crabWalk(t - 50, 5).dx === a.dx) {
        resting.add(a.frame)
      }
    }
    expect(steps).toBeGreaterThan(50)
    expect([...walking].sort()).toEqual([0, 1])
    expect([...resting]).toEqual([0])
  })
})

describe('fishJump', () => {
  it('没到时间和跳完之后不显示', () => {
    expect(fishJump(-1)).toBeNull()
    expect(fishJump(FISH_JUMP_MS)).toBeNull()
  })

  it('先跃起再落回水面', () => {
    const up = fishJump(FISH_JUMP_MS * 0.15)!
    const top = fishJump(FISH_JUMP_MS * 0.3)!
    const down = fishJump(FISH_JUMP_MS * 0.45)!
    expect(top.lift).toBeGreaterThan(up.lift)
    expect(top.lift).toBeGreaterThan(down.lift)
    expect(top.lift).toBeLessThanOrEqual(14)
    expect(up.fish && top.fish && down.fish).toBe(true)
  })

  it('一路向前游：起跳时抬头，落水前低头', () => {
    const up = fishJump(FISH_JUMP_MS * 0.1)!
    const top = fishJump(FISH_JUMP_MS * 0.3)!
    const down = fishJump(FISH_JUMP_MS * 0.5)!
    // forward 是沿鱼头方向前进的距离，pitch 是鱼头的仰角
    expect(top.forward).toBeGreaterThan(up.forward)
    expect(down.forward).toBeGreaterThan(top.forward)
    expect(up.pitch).toBeGreaterThan(20)
    expect(Math.abs(top.pitch)).toBeLessThan(5)
    expect(down.pitch).toBeLessThan(-20)
  })

  it('水花留在鱼落水的地方', () => {
    const last = fishJump(FISH_JUMP_MS * 0.6 - 1)!
    const splash = fishJump(FISH_JUMP_MS * 0.6)!
    expect(splash.forward).toBe(last.forward)
  })

  it('落水后只剩一圈散开、变淡的水花', () => {
    const early = fishJump(FISH_JUMP_MS * 0.7)!
    const late = fishJump(FISH_JUMP_MS * 0.95)!
    expect(early.fish).toBe(false)
    expect(late.ripple).toBeGreaterThan(early.ripple)
    expect(late.alpha).toBeLessThan(early.alpha)
  })
})

describe('fishSpots', () => {
  it('鱼只在离岸两到四格的开阔水面跳', () => {
    const terrain = island()
    const spots = fishSpots(terrain)
    expect(spots.length).toBeGreaterThan(20)
    for (const s of spots) {
      expect(terrain[s.y][s.x]).toBe('~')
      let nearest = 99
      for (let dy = -5; dy <= 5; dy++) {
        for (let dx = -5; dx <= 5; dx++) {
          if ((terrain[s.y + dy]?.[s.x + dx] ?? '~') !== '~') nearest = Math.min(nearest, Math.max(Math.abs(dx), Math.abs(dy)))
        }
      }
      expect(nearest).toBeGreaterThanOrEqual(2)
      expect(nearest).toBeLessThanOrEqual(4)
    }
  })

  it('礁石和它周围一圈不跳，免得鱼从石头里钻出来', () => {
    const terrain = island()
    const all = fishSpots(terrain)
    const reef = all[Math.floor(all.length / 2)]
    const spots = fishSpots(terrain, [reef])
    expect(spots.length).toBeLessThan(all.length)
    for (const s of spots) expect(Math.max(Math.abs(s.x - reef.x), Math.abs(s.y - reef.y))).toBeGreaterThan(1)
    // 离礁石远的地方不受影响
    expect(spots).toEqual(all.filter((s) => Math.max(Math.abs(s.x - reef.x), Math.abs(s.y - reef.y)) > 1))
  })

  it('没有地形或全是海时没有地方可跳', () => {
    expect(fishSpots([])).toEqual([])
    expect(fishSpots(Array.from({ length: 32 }, () => '~'.repeat(32)))).toEqual([])
  })
})

describe('图集', () => {
  /** 脚本里 FRAMES 列表的顺序，就是图集里的帧号。 */
  const start = spriteScript.indexOf('FRAMES = [')
  const names = spriteScript
    .slice(start + 'FRAMES = ['.length, spriteScript.indexOf(']', start))
    .replace(/#.*$/gm, '')
    .match(/[A-Z_]+/g) ?? []
  const camel = (s: string) => s.toLowerCase().replace(/_([a-z])/g, (_, c: string) => c.toUpperCase())

  it('每件点缀的帧号和画素材的脚本对得上', () => {
    expect(names.length).toBe(32)
    for (const [name, frame] of Object.entries(FRAME)) {
      expect(camel(names[frame]), `${name} → 第 ${frame} 帧`).toBe(name === 'crab' ? 'crabA' : name)
    }
  })

  it('螃蟹、蝴蝶和鱼的帧号也对得上', () => {
    expect(CRAB_FRAMES.map((f) => names[f])).toEqual(['CRAB_A', 'CRAB_B'])
    expect(BUTTERFLY_FRAMES.map((pair) => pair.map((f) => names[f]))).toEqual([
      ['BUTTERFLY_WHITE_OPEN', 'BUTTERFLY_WHITE_SHUT'],
      ['BUTTERFLY_ORANGE_OPEN', 'BUTTERFLY_ORANGE_SHUT'],
    ])
    expect(names[FISH_FRAME]).toBe('FISH')
  })

  it('图集是 8 列 4 行、每格 16 像素', () => {
    const bytes = atob(atlasUrl.slice(atlasUrl.indexOf(',') + 1))
    const u32 = (at: number) => ((bytes.charCodeAt(at) << 24) | (bytes.charCodeAt(at + 1) << 16) | (bytes.charCodeAt(at + 2) << 8) | bytes.charCodeAt(at + 3)) >>> 0
    // PNG 的 IHDR：第 16–23 字节是宽和高
    expect([u32(16), u32(20)]).toEqual([8 * 16, (names.length / 8) * 16])
  })
})
