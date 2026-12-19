import type { Building, Kind } from './api'

const roles = {
  home: 'resident', shop: 'baker', barn: 'farmer', windmill: 'farmer',
  planter: 'florist', clocktower: 'clockmaker', bench: 'reader', gazebo: 'reader',
  lamp: 'postman', greenhouse: 'gardener', well: 'traveler', tree: 'traveler',
} as const satisfies Record<Kind, string>

export const RESIDENTS = [...new Set(Object.values(roles))]
export type Resident = typeof RESIDENTS[number]

/** 每种角色至多一位。优先站在建筑前方，草稿只占位，不提前生成居民。 */
export function placeResidents(terrain: string[], buildings: Building[], draft: Building[]) {
  const occupied = new Set([...buildings, ...draft].map(b => `${b.x},${b.y}`))
  const people = new Map<Resident, { x: number; y: number; flip: boolean }>()
  for (const b of buildings) {
    const role = roles[b.kind]
    if (people.has(role)) continue
    for (const [dx, dy] of [[0, 1], [1, 0], [1, 1], [-1, 0], [0, -1]]) {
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
