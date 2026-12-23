import { describe, expect, it } from 'vitest'
import { type EventSourceLike, StreamMachine, VersionTracker, connectStream, retryDelay } from './stream'

describe('StreamMachine', () => {
  it('第一次连上也要求刷新（补上加载到连上之间的空档）', () => {
    expect(new StreamMachine().feed({ type: 'open' })).toEqual([{ type: 'resync' }])
  })

  it('浏览器自动重连成功后要求全量刷新一次', () => {
    const m = new StreamMachine()
    m.feed({ type: 'open' })
    expect(m.feed({ type: 'error', closed: false })).toEqual([])
    expect(m.feed({ type: 'open' })).toEqual([{ type: 'resync' }])
    // 之后正常推送不再刷新
    expect(m.feed({ type: 'island', data: '{"islandId":3,"version":7}' })).toEqual([
      { type: 'island', islandId: 3, version: 7 },
    ])
  })

  it('还没连上就出错、之后连上，也要求刷新', () => {
    const m = new StreamMachine()
    m.feed({ type: 'error', closed: false })
    expect(m.feed({ type: 'open' })).toEqual([{ type: 'resync' }])
  })

  it('连接被关闭时自己重连，等待逐次加长，连上后清零', () => {
    const m = new StreamMachine()
    expect(m.feed({ type: 'error', closed: true })).toEqual([{ type: 'reconnect', delayMs: 1000 }])
    expect(m.feed({ type: 'error', closed: true })).toEqual([{ type: 'reconnect', delayMs: 2000 }])
    expect(m.feed({ type: 'open' })).toEqual([{ type: 'resync' }])
    expect(m.feed({ type: 'error', closed: true })).toEqual([{ type: 'reconnect', delayMs: 1000 }])
  })

  it('服务端 resync 直接要求刷新', () => {
    const m = new StreamMachine()
    m.feed({ type: 'open' })
    expect(m.feed({ type: 'resync' })).toEqual([{ type: 'resync' }])
  })

  it('坏数据忽略', () => {
    const m = new StreamMachine()
    for (const data of ['', 'x', '{}', '{"islandId":"3","version":1}', 'null', '{"islandId":1.5,"version":2}']) {
      expect(m.feed({ type: 'island', data })).toEqual([])
    }
  })

  it('提案通知只带编号与状态，坏数据忽略', () => {
    const m = new StreamMachine()
    expect(m.feed({ type: 'proposal', data: '{"proposalId":9,"status":"pending"}' })).toEqual([
      { type: 'proposal', proposalId: 9, status: 'pending' },
    ])
    for (const data of ['', '{}', '{"proposalId":"9","status":"pending"}', '{"proposalId":9}', 'null']) {
      expect(m.feed({ type: 'proposal', data })).toEqual([])
    }
  })

  it('重连等待最多 30 秒', () => {
    expect(retryDelay(1)).toBe(1000)
    expect(retryDelay(20)).toBe(30_000)
  })
})

describe('VersionTracker', () => {
  it('乱序到达的旧通知被忽略', () => {
    const t = new VersionTracker()
    expect(t.accept(1, 5)).toBe(true)
    expect(t.accept(1, 7)).toBe(true)
    expect(t.accept(1, 6)).toBe(false)
    expect(t.accept(2, 1)).toBe(true)
  })

  it('a notice with the current version reloads, an older one does not', () => {
    const t = new VersionTracker()
    t.hold(1, 7)
    expect(t.accept(1, 7)).toBe(true)
    expect(t.accept(1, 7)).toBe(true)
    expect(t.accept(1, 6)).toBe(false)
  })

  it('已读到的快照版本挡住更旧的通知', () => {
    const t = new VersionTracker()
    t.hold(1, 9)
    t.hold(1, 4) // 只增不减
    expect(t.accept(1, 8)).toBe(false)
    expect(t.accept(1, 10)).toBe(true)
  })
})

class FakeSource implements EventSourceLike {
  readyState = 0
  closed = false
  private listeners = new Map<string, ((e: MessageEvent) => void)[]>()
  addEventListener(type: string, l: (e: MessageEvent) => void) {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), l])
  }
  close() {
    this.closed = true
    this.readyState = 2
  }
  emit(type: string, data = '') {
    for (const l of this.listeners.get(type) ?? []) l({ data } as MessageEvent)
  }
}

function harness() {
  const sources: FakeSource[] = []
  const timers: { fn: () => void; ms: number; cleared: boolean }[] = []
  const islands: [number, number][] = []
  const proposals: [number, string][] = []
  let resyncs = 0
  const close = connectStream(
    {
      onIsland: (id, v) => islands.push([id, v]),
      onResync: () => resyncs++,
      onProposal: (id, status) => proposals.push([id, status]),
    },
    {
      open: () => {
        const s = new FakeSource()
        sources.push(s)
        return s
      },
      setTimeout: (fn, ms) => {
        const t = { fn, ms, cleared: false }
        timers.push(t)
        return t
      },
      clearTimeout: (h) => {
        ;(h as { cleared: boolean }).cleared = true
      },
    },
  )
  return { sources, timers, islands, proposals, resyncs: () => resyncs, close }
}

describe('connectStream', () => {
  it('转发岛屿通知，断线重连后刷新', () => {
    const h = harness()
    const s = h.sources[0]
    s.readyState = 1
    s.emit('open')
    expect(h.resyncs()).toBe(1)
    s.emit('island', '{"islandId":4,"version":2}')
    expect(h.islands).toEqual([[4, 2]])
    expect(h.resyncs()).toBe(1)
    s.readyState = 0
    s.emit('error')
    s.readyState = 1
    s.emit('open')
    expect(h.resyncs()).toBe(2)
    expect(h.sources).toHaveLength(1)
  })

  it('转发提案通知', () => {
    const h = harness()
    const s = h.sources[0]
    s.emit('open')
    s.emit('proposal', '{"proposalId":3,"status":"confirmed"}')
    expect(h.proposals).toEqual([[3, 'confirmed']])
    expect(h.islands).toEqual([])
  })

  it('浏览器放弃重连时自己新建连接，旧连接的迟到事件不处理', () => {
    const h = harness()
    const first = h.sources[0]
    first.emit('open')
    first.readyState = 2
    first.emit('error')
    expect(h.timers).toHaveLength(1)
    expect(h.timers[0].ms).toBe(1000)
    h.timers[0].fn()
    expect(h.sources).toHaveLength(2)
    first.emit('island', '{"islandId":1,"version":1}')
    expect(h.islands).toEqual([])
    h.sources[1].emit('open')
    expect(h.resyncs()).toBe(2)
  })

  it('关闭后不再回调、不再重连', () => {
    const h = harness()
    const s = h.sources[0]
    s.emit('open')
    s.readyState = 2
    s.emit('error')
    h.close()
    expect(h.timers[0].cleared).toBe(true)
    s.emit('island', '{"islandId":1,"version":1}')
    expect(h.islands).toEqual([])
    expect(s.closed).toBe(true)
  })
})
