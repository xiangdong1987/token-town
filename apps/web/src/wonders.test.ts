import { describe, expect, it } from 'vitest'
import type { Island, Proposal, Wonder } from './api'
import {
  blockedTiles, builtWonders, ghostWonders, pieceOriginY, pieceSprites, texturesToDrop, usesPlaceholder, wonderAt,
  wonderCardActions, wonderLayoutKey, wonderTiles,
} from './wonders'

const wonder = (over: Partial<Wonder> = {}): Wonder => ({
  id: 7, title: '长城', description: '', model: '', pieces: 2, pieceHeight: 64,
  cells: [[1, 2, 0], [2, 2, 1]], state: 'live', ...over,
})
const island = (wonders?: Wonder[]): Pick<Island, 'wonders'> => ({ wonders })

describe('奇观数据', () => {
  it('wonderTiles 展平格子', () => {
    expect(wonderTiles([wonder(), wonder({ cells: [[5, 6, 0]] })])).toEqual([
      { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 5, y: 6 },
    ])
  })

  it('wonderAt 按格找到所属奇观，找不到返回 undefined', () => {
    const list = [wonder(), wonder({ id: 8, cells: [[5, 6, 0]] })]
    expect(wonderAt(list, 5, 6)?.id).toBe(8)
    expect(wonderAt(list, 2, 2)?.id).toBe(7)
    expect(wonderAt(list, 9, 9)).toBeUndefined()
  })

  it('builtWonders 给出场景要的字段，旧服务端没有 wonders 时为空', () => {
    expect(builtWonders(island([wonder({ state: 'hidden' })]))).toEqual([{
      key: 'wonder-7', pieces: 2, pieceHeight: 64, cells: [[1, 2, 0], [2, 2, 1]],
      state: 'hidden', ghost: false, atlas: '/api/v1/wonders/7/atlas.png',
    }])
    expect(builtWonders(island())).toEqual([])
  })

  it('占格不看状态（回放里已拆除的当时也立在那儿），只有半透明预览不占', () => {
    for (const state of ['live', 'hidden', 'removed'] as const) {
      expect(blockedTiles(builtWonders(island([wonder({ state })])))).toHaveLength(2)
    }
    const [built] = builtWonders(island([wonder()]))
    expect(blockedTiles([{ ...built, ghost: true }])).toEqual([])
    expect(blockedTiles([wonder({ state: 'removed' })])).toHaveLength(2)
  })

  it('wonderLayoutKey 只在格子、状态或岛变了时变化', () => {
    const key = (id: number, w: Wonder) => wonderLayoutKey(id, builtWonders(island([w])))
    const before = key(1, wonder())
    expect(key(1, wonder())).toBe(before)
    expect(key(1, wonder({ cells: [[1, 2, 0], [3, 2, 1]] }))).not.toBe(before)
    expect(key(1, wonder({ state: 'hidden' }))).not.toBe(before)
    expect(key(2, wonder())).not.toBe(before)
  })

  it("ghostWonders keeps only this island's pending wonder proposals", () => {
    const proposal = (id: number, islandId: number) =>
      ({
        id,
        kind: 'wonder',
        payload: {
          kind: 'wonder', islandId, title: '长城', description: '', model: '', pieces: 2, pieceHeight: 64,
          content: 'QUJD', cells: [[1, 2, 0], [2, 2, 1]],
        },
      }) as Proposal
    const note = { id: 3, kind: 'note', payload: { kind: 'note', islandId: 1, aboutSeq: 1, text: '' } } as Proposal
    const pending = [proposal(9, 1), note, proposal(4, 2), proposal(5, 1)]
    const ghosts = ghostWonders(pending, 1)
    expect(ghosts.map((w) => w.key)).toEqual(['wonder-ghost-5', 'wonder-ghost-9'])
    expect(ghosts[0]).toEqual({
      key: 'wonder-ghost-5', pieces: 2, pieceHeight: 64, cells: [[1, 2, 0], [2, 2, 1]],
      state: 'live', ghost: true, atlas: 'data:image/png;base64,QUJD',
    })
    // 岛页每秒重算一次：列表顺序变了，图层的键也不能变
    expect(wonderLayoutKey(1, ghostWonders([...pending].reverse(), 1))).toBe(wonderLayoutKey(1, ghosts))
    expect(blockedTiles(ghosts)).toEqual([])
    expect(ghostWonders(pending, null)).toEqual([])
  })

  it('pieceOriginY 让 (16, pieceHeight - 8) 对准格中心', () => {
    expect(pieceOriginY(96)).toBe(88 / 96)
  })

  it('pieceSprites sorts back to front and carries the piece index as frame', () => {
    const [w] = builtWonders(island([wonder({ pieces: 3, cells: [[4, 5, 2], [1, 2, 0], [3, 2, 1]] })]))
    expect(pieceSprites(w)).toEqual([
      { x: 1, y: 2, frame: 0, depth: 13 },
      { x: 3, y: 2, frame: 1, depth: 15 },
      { x: 4, y: 5, frame: 2, depth: 19 },
    ])
  })

  it('texturesToDrop keeps wanted keys and never touches non-wonder textures', () => {
    const loaded = ['scenery', 'sprite-shop', 'wonder-1', 'wonder-2', 'rocket']
    expect(texturesToDrop(loaded, ['wonder-2', 'wonder-3'])).toEqual(['wonder-1'])
    expect(texturesToDrop(loaded, [])).toEqual(['wonder-1', 'wonder-2'])
  })

  it('usesPlaceholder is true while loading, after a failed load, and for hidden or removed wonders', () => {
    const [w] = builtWonders(island([wonder()]))
    const ready = new Set([w.key])
    // 贴图还没到和加载失败一样：键不在 ready 里
    expect(usesPlaceholder(w, new Set())).toBe(true)
    expect(usesPlaceholder(w, ready)).toBe(false)
    expect(usesPlaceholder({ ...w, state: 'hidden' }, ready)).toBe(true)
    expect(usesPlaceholder({ ...w, state: 'removed' }, ready)).toBe(true)
    expect(usesPlaceholder({ ...w, atlas: '' }, ready)).toBe(true)
  })
})

describe('信息牌按钮', () => {
  const owner = { isOwner: true, loggedIn: true, replaying: false }
  const other = { isOwner: false, loggedIn: true, replaying: false }

  it('岛主可以拆除展示中和被隐藏的奇观', () => {
    expect(wonderCardActions(wonder(), owner)).toEqual(['remove'])
    expect(wonderCardActions(wonder({ state: 'hidden' }), owner)).toEqual(['remove'])
  })

  it('登录的别人只能举报展示中的奇观', () => {
    expect(wonderCardActions(wonder(), other)).toEqual(['report'])
    expect(wonderCardActions(wonder({ state: 'hidden' }), other)).toEqual([])
  })

  it('访客和回放中没有按钮', () => {
    expect(wonderCardActions(wonder(), { isOwner: false, loggedIn: false, replaying: false })).toEqual([])
    expect(wonderCardActions(wonder(), { ...owner, replaying: true })).toEqual([])
    expect(wonderCardActions(wonder(), { ...other, replaying: true })).toEqual([])
  })
})
