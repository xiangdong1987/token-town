import type { Building, Kind } from './api'

const roles = {
  home: 'resident', shop: 'baker', barn: 'farmer', windmill: 'farmer',
  planter: 'florist', clocktower: 'clockmaker', bench: 'reader', gazebo: 'reader',
  lamp: 'postman', greenhouse: 'gardener', well: 'traveler', tree: 'traveler',
  desk: 'programmer', studio: 'programmer', fountain: 'resident', fruitstall: 'farmer',
  mailbox: 'postman', maple: 'traveler', signpost: 'traveler', mushrooms: 'gardener',
} as const satisfies Record<Kind, string>

export const RESIDENTS = [...new Set(Object.values(roles))]
export type Resident = typeof RESIDENTS[number]

/** 每种角色至多一位。优先站在建筑前方，草稿只占位，不提前生成居民。 */
export function placeResidents(terrain: string[], buildings: Building[], draft: Building[]) {
  const occupied = new Set([...buildings, ...draft].map(b => `${b.x},${b.y}`))
  const people = new Map<Resident, { x: number; y: number; flip: boolean }>()
  // 工作室与电脑桌同时存在时，程序员优先在电脑桌旁出现。
  for (const b of [...buildings].sort((a, b) => Number(b.kind === 'desk') - Number(a.kind === 'desk'))) {
    const role = roles[b.kind]
    if (people.has(role)) continue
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
