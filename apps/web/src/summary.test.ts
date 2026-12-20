import { afterEach, describe, expect, it } from 'vitest'
import type { Summary } from './api'
import { setLocale } from './i18n'
import { awardLine, shouldOpenSummary, summaryAwards } from './summary'

function summary(extra: Partial<Summary> = {}): Summary {
  return { islandId: 1, lastReadSeq: 3, currentSeq: 3, counts: {}, recent: [], awards: [], awardCursor: 0, ...extra }
}

const SOLD = { seq: 4, occurredAt: '2026-12-18T00:00:00Z', actor: 'b', payload: { type: 'sold', purchase_id: 1, buyer: 'b', name: '拿铁', price: 5 } } as const

describe('shouldOpenSummary', () => {
  it('有别人留下的未读动静时打开', () => {
    expect(shouldOpenSummary(summary({ currentSeq: 4, counts: { sold: 1 }, recent: [SOLD] }))).toBe(true)
  })

  it('没有未读动静也没有奖励时不打开', () => {
    expect(shouldOpenSummary(summary())).toBe(false)
    // 只有岛主自己的操作：序号前进了但没有可说的
    expect(shouldOpenSummary(summary({ currentSeq: 5 }))).toBe(false)
    // 序号没前进时，旧数据里的计数不算
    expect(shouldOpenSummary(summary({ counts: { sold: 1 } }))).toBe(false)
  })

  it('只有未看过的贡献奖励时也打开', () => {
    expect(shouldOpenSummary(summary({ awards: [{ ledgerId: 9, pr: 7, amount: 50 }], awardCursor: 9 }))).toBe(true)
  })

  it('旧服务端不给 awards 时照旧判断', () => {
    const old = summary()
    delete old.awards
    expect(shouldOpenSummary(old)).toBe(false)
    expect(summaryAwards(old)).toEqual([])
  })
})

describe('awardLine', () => {
  afterEach(() => setLocale('zh', false))

  it('中英文各一行，按 PR 编号与金额填写', () => {
    expect(awardLine({ ledgerId: 9, pr: 7, amount: 50 })).toBe('你的贡献 PR #7 获得奖励 50 币')
    setLocale('en', false)
    expect(awardLine({ ledgerId: 9, pr: 7, amount: 50 })).toBe('Your contribution PR #7 earned 50 coins')
  })
})
