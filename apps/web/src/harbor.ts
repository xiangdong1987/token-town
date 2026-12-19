import type { Building } from './api'
import { tileToScreen } from './iso'

export const HARBOR_ART = ['sailboat', 'rowboat', 'gull'] as const

/** 只在港口附近布置船只，船身四周留出水面，优先选择建筑前方。 */
export function moorings(terrain: string[], buildings: Building[]) {
  const harbor = buildings.find(b => b.kind === 'fishstall') ??
    buildings.find(b => b.kind === 'boathouse' || b.kind === 'lighthouse')
  if (!harbor) return []
  const choices = []
  for (let y = harbor.y - 6; y <= harbor.y + 6; y++) {
    for (let x = harbor.x - 6; x <= harbor.x + 6; x++) {
      if (![y - 1, y, y + 1].every(row => x > 0 && terrain[row]?.slice(x - 1, x + 2) === '~~~')) continue
      const dx = x - harbor.x, dy = y - harbor.y
      const score = dx * dx + dy * dy - (dx + dy) * 2
      choices.push({ ...tileToScreen(x, y), score })
    }
  }
  choices.sort((a, b) => a.score - b.score)
  const first = choices[0]
  if (!first) return []
  const second = choices.find(p => Math.abs(p.sx - first.sx) >= 55)
  return second ? [first, second] : [first]
}
