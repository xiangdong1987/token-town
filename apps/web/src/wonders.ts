// 岛上奇观（占多格的作品）在网页上的数据与占格。纯函数，不依赖 Phaser。
import { type Island, type Wonder, type WonderCell, wonderAtlasUrl } from './api'

/** 地图要画的一件奇观；ghost 是待确认提案的半透明预览，不占格。 */
export interface SceneWonder {
  key: string
  pieces: number
  pieceHeight: number
  cells: WonderCell[]
  state: Wonder['state']
  ghost: boolean
  atlas: string
}

export function wonderTiles(wonders: { cells: WonderCell[] }[]): { x: number; y: number }[] {
  return wonders.flatMap((w) => w.cells.map(([x, y]) => ({ x, y })))
}

/** 被奇观占住、别的东西不能用的格子：被隐藏的照样占，已拆除的（只在回放里出现）和预览不占。 */
export function blockedTiles(wonders: { cells: WonderCell[]; state: Wonder['state']; ghost?: boolean }[]) {
  return wonderTiles(wonders.filter((w) => !w.ghost && w.state !== 'removed'))
}

export function wonderAt<T extends { cells: WonderCell[] }>(wonders: T[], x: number, y: number): T | undefined {
  return wonders.find((w) => w.cells.some(([u, v]) => u === x && v === y))
}

export function builtWonders(island: Pick<Island, 'wonders'>): SceneWonder[] {
  return (island.wonders ?? []).map(({ id, pieces, pieceHeight, cells, state }) => ({
    key: `wonder-${id}`, pieces, pieceHeight, cells, state, ghost: false, atlas: wonderAtlasUrl(id),
  }))
}

/** 内容没变时字符串不变：岛页每秒刷新一次，图层据此决定要不要重建。 */
export function wonderLayoutKey(islandId: number | null, wonders: SceneWonder[]): string {
  return JSON.stringify([islandId, wonders.map((w) => [w.key, w.pieces, w.pieceHeight, w.cells, w.state, w.ghost, w.atlas])])
}

/** 贴图纵向原点：每块的 (16, pieceHeight - 8) 对准所在格中心。 */
export function pieceOriginY(pieceHeight: number): number {
  return (pieceHeight - 8) / pieceHeight
}
