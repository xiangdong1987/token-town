import type { Building } from './api'
import type { BuiltinKind } from './sprites'

const roles = {
  home: 'resident', shop: 'baker', barn: 'farmer', windmill: 'farmer',
  planter: 'florist', clocktower: 'clockmaker', bench: 'reader', gazebo: 'reader',
  lamp: 'postman', greenhouse: 'gardener', well: 'traveler', tree: 'traveler',
  desk: 'programmer', studio: 'programmer', fountain: 'resident', fruitstall: 'farmer',
  mailbox: 'postman', maple: 'traveler', signpost: 'traveler', mushrooms: 'gardener',
  lighthouse: 'traveler', boathouse: 'fisher', fishstall: 'fisher', fishcrate: 'fisher', lifebuoy: 'traveler',
  launchpad: 'programmer',
} as const satisfies Record<BuiltinKind, string>

export const RESIDENTS = [...new Set(Object.values(roles))]
export type Resident = typeof RESIDENTS[number]

/** 每种角色至多一位。优先站在建筑前方，草稿只占位，不提前生成居民。 */
export function placeResidents(terrain: string[], buildings: Building[], draft: Building[],
  blocked: { x: number; y: number }[] = []) {
  const occupied = new Set([...buildings, ...draft, ...blocked].map(b => `${b.x},${b.y}`))
  const people = new Map<Resident, { x: number; y: number; flip: boolean }>()
  // 有专属工作地点的居民优先在工位旁出现。
  const workplace = (b: Building) => Number(b.kind === 'desk' || b.kind === 'fishstall')
  for (const b of [...buildings].sort((a, b) => workplace(b) - workplace(a))) {
    // 贡献装饰不引来居民
    const role = roles[b.kind as BuiltinKind] as Resident | undefined
    if (!role || people.has(role)) continue
    const front = b.kind === 'desk' ? [[1, 0], [0, 1]] : [[0, 1], [1, 0]]
    for (const [dx, dy] of [...front, [1, 1], [-1, 0], [0, -1]]) {
      const x = b.x + dx
      const y = b.y + dy
      const key = `${x},${y}`
      if (terrain[y]?.[x] !== '.' || occupied.has(key)) continue
      people.set(role, { x, y, flip: dx > dy })
      occupied.add(key)
      break
    }
  }
  return people
}
