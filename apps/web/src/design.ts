import type { Island } from './api'
import type { Edit } from './generated/Edit'
import type { Target } from './generated/Target'
import type { Tone } from './generated/Tone'
import type { Surface } from './generated/Surface'

export const targets: Record<Target, string> = { town: '小镇', shop: '店铺', product: '商品' }
export const surfaces: Record<Surface, string> = { stone: '青石', brick: '红砖', wood: '木板', sand: '沙土', natural: '原貌' }
export const tones: Record<Tone, string> = { original: '原色', rose: '蔷薇', mint: '薄荷', dusk: '暮紫' }
export const tint: Record<Tone, number> = { original: 0xffffff, rose: 0xffa4aa, mint: 0xa2ffe3, dusk: 0xc3b2ff }

export function describeEdit(edit: Edit): string {
  switch (edit.type) {
    case 'rename': return `${targets[edit.target]}改名为「${edit.name}」`
    case 'river': return `调整河道 · ${edit.tiles.length} 格`
    case 'pave': return `${edit.tiles.length} 格地面 · ${surfaces[edit.surface]}`
    case 'move': return `搬迁建筑 (${edit.x},${edit.y}) → (${edit.to})`
    case 'paint': return `建筑换色 (${edit.x},${edit.y}) · ${tones[edit.tone]}`
    case 'remove': return `拆除建筑 (${edit.x},${edit.y})`
  }
}

export function previewDesign(island: Pick<Island, 'buildings' | 'paving' | 'tones' | 'terrain'>, edit?: Edit) {
  const paving = { ...island.paving }
  const colors = { ...island.tones }
  let buildings = island.buildings
  const terrain = [...island.terrain]
  if (edit?.type === 'river') {
    for (const [x, y] of edit.tiles) {
      const row = terrain[y]
      terrain[y] = row.slice(0, x) + (row[x] === '=' ? '.' : '=') + row.slice(x + 1)
      delete paving[x + ',' + y]
    }
  } else if (edit?.type === 'pave') {
    for (const tile of edit.tiles) paving[tile.join(',')] = edit.surface
  } else if (edit && edit.type !== 'rename') {
    const key = `${edit.x},${edit.y}`
    if (edit.type === 'paint') colors[key] = edit.tone
    else {
      const match = (b: Island['buildings'][number]) => b.x === edit.x && b.y === edit.y
      if (edit.type === 'move') {
        const [x, y] = edit.to
        buildings = buildings.map(b => match(b) ? { ...b, x, y } : b)
        if (colors[key]) colors[edit.to.join(',')] = colors[key]
      } else buildings = buildings.filter(b => !match(b))
      delete colors[key]
    }
  }
  return { terrain, buildings, paving, tones: colors }
}
