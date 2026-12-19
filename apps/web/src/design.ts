import type { Island } from './api'
import { t } from './i18n'
import type { MessageKey } from './locales'
import type { Edit } from './generated/Edit'
import type { Target } from './generated/Target'
import type { Tone } from './generated/Tone'
import type { Surface } from './generated/Surface'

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
