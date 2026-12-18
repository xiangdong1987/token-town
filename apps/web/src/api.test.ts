import { describe, expect, it } from 'vitest'
import { EVENTS_PAGE, type IslandEvent, pageEvents } from './api'

function fakeHistory(total: number) {
  const calls: number[] = []
  const fetchPage = async (after: number): Promise<IslandEvent[]> => {
    calls.push(after)
    const out: IslandEvent[] = []
    for (let seq = after + 1; seq <= Math.min(total, after + EVENTS_PAGE); seq++) {
      out.push({ seq, occurredAt: '', actor: 'a', payload: { type: 'restocked', added: 1, stock: 1 } })
    }
    return out
  }
  return { calls, fetchPage }
}

describe('pageEvents', () => {
  it('按游标往后读到某页不满为止', async () => {
    const h = fakeHistory(120)
    const r = await pageEvents(h.fetchPage, 0)
    expect(r.truncated).toBe(false)
    expect(r.events.map((e) => e.seq)).toEqual(Array.from({ length: 120 }, (_, i) => i + 1))
    expect(h.calls).toEqual([0, 50, 100])
  })

  it('增量：只读给定序号之后的', async () => {
    const h = fakeHistory(53)
    const r = await pageEvents(h.fetchPage, 50)
    expect(r.events.map((e) => e.seq)).toEqual([51, 52, 53])
    expect(h.calls).toEqual([50])
  })

  it('整页正好读完时多读一页空页', async () => {
    const h = fakeHistory(100)
    const r = await pageEvents(h.fetchPage, 0)
    expect(r.truncated).toBe(false)
    expect(h.calls).toEqual([0, 50, 100])
  })

  it('达到页数上限时标记截断', async () => {
    const h = fakeHistory(500)
    const r = await pageEvents(h.fetchPage, 0, 2)
    expect(r.truncated).toBe(true)
    expect(r.events).toHaveLength(100)
  })
})
