import { afterEach, describe, expect, it } from 'vitest'
import type { EventPayload, IslandEvent } from './api'
import { describeEvent, findSoldSeq, historyRows, kindName, replayNodes, summaryLines } from './events'
import { setLocale } from './i18n'

function ev(seq: number, payload: EventPayload, extra: Partial<IslandEvent> = {}): IslandEvent {
  return { seq, occurredAt: '2026-12-18T00:00:00Z', actor: 'a', payload, ...extra }
}

const HISTORY: IslandEvent[] = [
  ev(1, { type: 'settled', nickname: '阿青', balance: 100 }),
  ev(2, { type: 'built', kind: 'tree', x: 1, y: 1, name: null }),
  ev(3, { type: 'built', kind: 'home', x: 2, y: 2, name: null }),
  ev(4, { type: 'built', kind: 'shop', x: 3, y: 3, name: 'Fufu' }),
  ev(5, { type: 'shop_opened', name: 'Fufu' }),
  ev(6, { type: 'listed', name: '拿铁', icon: 'coffee', price: 5, stock: 5 }),
  ev(7, { type: 'sold', purchase_id: 41, buyer: '小林', name: '拿铁', price: 5 }),
  ev(8, { type: 'note_written', content_id: 9, about_seq: 7 }),
  ev(9, { type: 'sold', purchase_id: 42, buyer: '小周', name: '拿铁', price: 5 }),
  ev(10, { type: 'message_left', content_id: 10 }),
]

describe('replayNodes', () => {
  it('列出建造前、开张、上架、每笔成交', () => {
    expect(replayNodes(HISTORY)).toEqual([
      { seq: 1, label: '建造前' },
      { seq: 3, label: '第一座住宅建成后' },
      { seq: 5, label: '「Fufu」开张后' },
      { seq: 6, label: '上架「拿铁」后' },
      { seq: 7, label: '第 1 笔成交后（小林）' },
      { seq: 9, label: '第 2 笔成交后（小周）' },
    ])
  })

  it('没有建造时没有「建造前」', () => {
    expect(replayNodes(HISTORY.slice(0, 1))).toEqual([])
  })
})

describe('findSoldSeq', () => {
  it('按 purchase_id 找到卖出事件', () => {
    expect(findSoldSeq(HISTORY, 42)).toBe(9)
    expect(findSoldSeq(HISTORY, 99)).toBeNull()
  })
})

describe('historyRows', () => {
  it('手记挂在所写事件下面，不单独成行', () => {
    const rows = historyRows(HISTORY)
    expect(rows.map((r) => r.event.seq)).toEqual([1, 2, 3, 4, 5, 6, 7, 9, 10])
    expect(rows.find((r) => r.event.seq === 7)?.notes.map((n) => n.seq)).toEqual([8])
  })

  it('所写事件不在列表里的手记单独成行', () => {
    const rows = historyRows([ev(8, { type: 'note_written', content_id: 9, about_seq: 3 })])
    expect(rows).toHaveLength(1)
    expect(rows[0].notes).toEqual([])
  })
})

describe('summaryLines', () => {
  it('卖出在前、留言其次，其余合并', () => {
    expect(summaryLines({ message_left: 2, sold: 3, bought: 1, x: 0 })).toEqual(['卖出 3 件', '收到 2 条留言', '其他动静 1 条'])
    expect(summaryLines({})).toEqual([])
  })
})

describe('describeEvent', () => {
  it('手记说明所写的是哪一条', () => {
    expect(describeEvent({ type: 'note_written', content_id: 1, about_seq: 7 })).toContain('第 7 条')
  })
})

describe('奇观事件', () => {
  // title 由服务端在岛史里附带，生成的类型里没有
  const placed = (title?: string) => ({ type: 'wonder_placed', title }) as unknown as EventPayload
  const removed = (title?: string) => ({ type: 'wonder_removed', title }) as unknown as EventPayload

  afterEach(() => setLocale('zh', false))

  it('有标题时带上标题，没有时用无标题文案', () => {
    expect(describeEvent(placed('长城'))).toBe('建成奇观《长城》')
    expect(describeEvent(removed('长城'))).toBe('拆除奇观《长城》')
    expect(describeEvent(placed())).toBe('建成了一件奇观')
    expect(describeEvent(removed())).toBe('拆除了一件奇观')
    setLocale('en', false)
    expect(describeEvent(placed('长城'))).toBe('Built the wonder “长城”')
    expect(describeEvent(removed('长城'))).toBe('Removed the wonder “长城”')
    expect(describeEvent(placed())).toBe('Built a wonder')
    expect(describeEvent(removed())).toBe('Removed a wonder')
  })

  it('建成和拆除都是回放节点', () => {
    expect(replayNodes([ev(3, placed('长城')), ev(5, removed('长城')), ev(6, placed())])).toEqual([
      { seq: 3, label: '建成奇观《长城》后' },
      { seq: 5, label: '拆除奇观《长城》后' },
      { seq: 6, label: '建成了一件奇观后' },
    ])
  })
})

describe('英文', () => {
  afterEach(() => setLocale('zh', false))

  it('事件说明、回放节点、摘要与建筑名跟随语言切换', () => {
    setLocale('en', false)
    expect(kindName('fishstall')).toBe('Fish stall')
    expect(describeEvent({ type: 'built', x: 3, y: 4, kind: 'home', name: null })).toBe('Built Home at (3, 4)')
    expect(replayNodes(HISTORY)[4]).toEqual({ seq: 7, label: 'After sale #1 (小林)' })
    expect(summaryLines({ sold: 3, bought: 1 })).toEqual(['Sold: 3', 'Other: 1'])
    setLocale('zh', false)
    expect(kindName('fishstall')).toBe('鱼摊')
  })
})
