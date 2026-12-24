// 岛上奇观（占多格的作品）在网页上的数据与占格。纯函数，不依赖 Phaser。
import { type Island, type Proposal, type Wonder, type WonderCell, wonderAtlasUrl } from './api'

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

/**
 * 被奇观占住、别的东西不能用的格子：除了预览都占，不看状态。
 * removed 只出现在回放里，表示那一刻它还立在岛上。
 */
export function blockedTiles(wonders: { cells: WonderCell[]; ghost?: boolean }[]) {
  return wonderTiles(wonders.filter((w) => !w.ghost))
}

export function wonderAt<T extends { cells: WonderCell[] }>(wonders: T[], x: number, y: number): T | undefined {
  return wonders.find((w) => w.cells.some(([u, v]) => u === x && v === y))
}

/** 信息牌上给这位访问者的按钮：岛主拆除，登录的别人举报展示中的；访客和回放中没有。 */
export function wonderCardActions(
  w: Wonder,
  viewer: { isOwner: boolean; loggedIn: boolean; replaying: boolean },
): ('remove' | 'report')[] {
  if (viewer.replaying || w.state === 'removed') return []
  if (viewer.isOwner) return ['remove']
  return viewer.loggedIn && w.state === 'live' ? ['report'] : []
}

export function builtWonders(island: Pick<Island, 'wonders'>): SceneWonder[] {
  return (island.wonders ?? []).map(({ id, pieces, pieceHeight, cells, state }) => ({
    key: `wonder-${id}`, pieces, pieceHeight, cells, state, ghost: false, atlas: wonderAtlasUrl(id),
  }))
}

/** 这座岛上待确认的奇观提案，画成半透明预览；按提案号排序，列表顺序变了图层也不重建。 */
export function ghostWonders(pending: Proposal[], islandId: number | null): SceneWonder[] {
  return pending
    .filter((p): p is Extract<Proposal, { kind: 'wonder' }> => p.kind === 'wonder' && p.payload.islandId === islandId)
    .sort((a, b) => a.id - b.id)
    .map(({ id, payload: { pieces, pieceHeight, cells, content } }) => ({
      key: `wonder-ghost-${id}`, pieces, pieceHeight, cells, state: 'live', ghost: true,
      atlas: `data:image/png;base64,${content}`,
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

/** 一块贴图：x、y 是所在的格子，frame 是图集里第几块。 */
export interface PieceSprite {
  x: number
  y: number
  frame: number
  depth: number
}

/** 从后往前排；深度和建筑一样按「列 + 行」。 */
export function pieceSprites(w: SceneWonder): PieceSprite[] {
  return w.cells
    .map(([x, y, frame]) => ({ x, y, frame, depth: 10 + x + y }))
    .sort((a, b) => a.depth - b.depth)
}

/** 已经载入、但现在用不着的奇观贴图；别的贴图一概不动。 */
export function texturesToDrop(loaded: string[], wanted: string[]): string[] {
  return loaded.filter((key) => key.startsWith('wonder-') && !wanted.includes(key))
}

/** 这件奇观现在该画占位块：贴图还没到或加载失败、state 不是 live、或 atlas 为空。 */
export function usesPlaceholder(w: SceneWonder, ready: ReadonlySet<string>): boolean {
  return !ready.has(w.key) || w.state !== 'live' || !w.atlas
}
