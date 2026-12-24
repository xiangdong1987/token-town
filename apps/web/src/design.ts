import type { Island } from './api'
import { t } from './i18n'
import type { MessageKey } from './locales'
import type { Edit } from './generated/Edit'
import type { Target } from './generated/Target'
import type { Tone } from './generated/Tone'
import type { Surface } from './generated/Surface'
import { blockedTiles } from './wonders'

/** 词条键：显示时用 t() 取，才能跟随语言切换。 */
export const targets: Record<Target, MessageKey> = { town: 'design.target_town', shop: 'design.target_shop', product: 'design.target_product' }
export const surfaces: Record<Surface, MessageKey> = {
  stone: 'design.surface_stone', brick: 'design.surface_brick', wood: 'design.surface_wood', sand: 'design.surface_sand', natural: 'design.surface_natural',
}
export const tones: Record<Tone, MessageKey> = { original: 'design.tone_original', rose: 'design.tone_rose', mint: 'design.tone_mint', dusk: 'design.tone_dusk' }
export const tint: Record<Tone, number> = { original: 0xffffff, rose: 0xffa4aa, mint: 0xa2ffe3, dusk: 0xc3b2ff }

export function describeEdit(edit: Edit): string {
  switch (edit.type) {
    case 'rename': return t('design.editRename', { target: t(targets[edit.target]), name: edit.name })
    case 'river': return t('design.editRiver', { n: edit.tiles.length })
    case 'pave': return t('design.editPave', { n: edit.tiles.length, surface: t(surfaces[edit.surface]) })
    case 'move': return t('design.editMove', { x: edit.x, y: edit.y, to: String(edit.to) })
    case 'paint': return t('design.editPaint', { x: edit.x, y: edit.y, tone: t(tones[edit.tone]) })
    case 'remove': return t('design.editRemove', { x: edit.x, y: edit.y })
  }
}

export function previewDesign(island: Pick<Island, 'buildings' | 'paving' | 'tones' | 'terrain' | 'wonders'>, edit?: Edit) {
  const paving = { ...island.paving }
  const colors = { ...island.tones }
  let buildings = island.buildings
  const terrain = [...island.terrain]
  // 服务端会整条拒绝压到奇观上的挖河和搬迁，预演也整条不动
  const taken = blockedTiles(island.wonders ?? [])
  const underWonder = ([x, y]: [number, number]) => taken.some(c => c.x === x && c.y === y)
  const refused = (edit?.type === 'river' && edit.tiles.some(underWonder)) ||
    (edit?.type === 'move' && underWonder(edit.to))
  const change = refused ? undefined : edit
  if (change?.type === 'river') {
    for (const [x, y] of change.tiles) {
      const row = terrain[y]
      terrain[y] = row.slice(0, x) + (row[x] === '=' ? '.' : '=') + row.slice(x + 1)
      delete paving[x + ',' + y]
    }
  } else if (change?.type === 'pave') {
    for (const tile of change.tiles) paving[tile.join(',')] = change.surface
  } else if (change && change.type !== 'rename') {
    const key = `${change.x},${change.y}`
    if (change.type === 'paint') colors[key] = change.tone
    else {
      const match = (b: Island['buildings'][number]) => b.x === change.x && b.y === change.y
      if (change.type === 'move') {
        const [x, y] = change.to
        buildings = buildings.map(b => match(b) ? { ...b, x, y } : b)
        if (colors[key]) colors[change.to.join(',')] = colors[key]
      } else buildings = buildings.filter(b => !match(b))
      delete colors[key]
    }
  }
  return { terrain, buildings, paving, tones: colors }
}
