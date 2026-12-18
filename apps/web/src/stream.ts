// 实时通知（SSE）：服务端只推「某岛版本变了」与「请全量刷新」，客户端据此重读，不累加任何数值。
//
// 纯逻辑（StreamMachine、VersionTracker）与 EventSource 包装（connectStream）分开，前者可单测。

/** 连接上发生的事。 */
export type StreamInput =
  | { type: 'open' }
  /** closed：浏览器已放弃自动重连（例如服务端返回了非 SSE 响应），需要我们自己重连。 */
  | { type: 'error'; closed: boolean }
  | { type: 'island'; data: string }
  | { type: 'resync' }

/** 要做的事。 */
export type StreamOutput =
  | { type: 'island'; islandId: number; version: number }
  | { type: 'resync' }
  | { type: 'reconnect'; delayMs: number }

/** 自己重连的等待：1 s 起翻倍，最多 30 s。 */
export function retryDelay(failures: number): number {
  return Math.min(30_000, 1000 * 2 ** Math.max(0, failures - 1))
}

/**
 * 连接状态机：第一次连上什么都不做（页面刚加载过）；出过错之后再连上，
 * 期间可能漏了通知，要求全量刷新；服务端推 resync 时也全量刷新。
 */
export class StreamMachine {
  private everOpened = false
  private broken = false
  private failures = 0

  feed(input: StreamInput): StreamOutput[] {
    switch (input.type) {
      case 'open': {
        const reconnected = this.everOpened || this.broken
        this.everOpened = true
        this.broken = false
        this.failures = 0
        return reconnected ? [{ type: 'resync' }] : []
      }
      case 'error':
        this.broken = true
        if (!input.closed) return []
        this.failures++
        return [{ type: 'reconnect', delayMs: retryDelay(this.failures) }]
      case 'resync':
        return [{ type: 'resync' }]
      case 'island': {
        const n = parseIslandData(input.data)
        return n ? [{ type: 'island', ...n }] : []
      }
    }
  }
}

function parseIslandData(data: string): { islandId: number; version: number } | null {
  try {
    const v = JSON.parse(data) as unknown
    if (typeof v !== 'object' || v === null) return null
    const { islandId, version } = v as Record<string, unknown>
    if (!Number.isInteger(islandId) || !Number.isInteger(version)) return null
    return { islandId: islandId as number, version: version as number }
  } catch {
    return null
  }
}

/**
 * 每座岛已持有的版本。并发提交时通知可能乱序到达：版本不新于已持有的通知直接忽略。
 * 读到岛屿快照（非回放）后也记一笔，避免自己刚写完又被自己的通知触发重读。
 */
export class VersionTracker {
  private held = new Map<number, number>()

  /** 记下已持有的版本（只增不减）。 */
  hold(islandId: number, version: number): void {
    if (version > (this.held.get(islandId) ?? -1)) this.held.set(islandId, version)
  }

  /** 通知是否比已持有的新；是则记下。 */
  accept(islandId: number, version: number): boolean {
    if (version <= (this.held.get(islandId) ?? -1)) return false
    this.held.set(islandId, version)
    return true
  }
}

/** EventSource 里用到的部分，便于测试替换。 */
export interface EventSourceLike {
  readonly readyState: number
  addEventListener(type: string, listener: (e: MessageEvent) => void): void
  close(): void
}

export interface StreamDeps {
  open: (url: string) => EventSourceLike
  setTimeout: (fn: () => void, ms: number) => unknown
  clearTimeout: (handle: unknown) => void
}

const EVENT_SOURCE_CLOSED = 2

const browserDeps = (): StreamDeps => ({
  open: (url) => new EventSource(url, { withCredentials: true }),
  setTimeout: (fn, ms) => window.setTimeout(fn, ms),
  clearTimeout: (h) => window.clearTimeout(h as number),
})

/**
 * 连接 /api/v1/stream。onIsland 收到某岛新版本；onResync 在断线重连后或服务端要求时调用。
 * 返回关闭函数。
 */
export function connectStream(
  onIsland: (islandId: number, version: number) => void,
  onResync: () => void,
  deps: StreamDeps = browserDeps(),
): () => void {
  const machine = new StreamMachine()
  let source: EventSourceLike | null = null
  let timer: unknown = null
  let stopped = false

  const run = (outputs: StreamOutput[]) => {
    for (const o of outputs) {
      if (o.type === 'island') onIsland(o.islandId, o.version)
      else if (o.type === 'resync') onResync()
      else {
        source?.close()
        source = null
        timer = deps.setTimeout(() => {
          timer = null
          if (!stopped) connect()
        }, o.delayMs)
      }
    }
  }

  const connect = () => {
    const s = deps.open('/api/v1/stream')
    source = s
    // 旧连接被替换后，它迟到的回调一律不处理
    const live = (input: StreamInput) => {
      if (!stopped && source === s) run(machine.feed(input))
    }
    s.addEventListener('open', () => live({ type: 'open' }))
    s.addEventListener('error', () => live({ type: 'error', closed: s.readyState === EVENT_SOURCE_CLOSED }))
    s.addEventListener('island', (e) => live({ type: 'island', data: String(e.data) }))
    s.addEventListener('resync', () => live({ type: 'resync' }))
  }

  connect()
  return () => {
    stopped = true
    if (timer !== null) deps.clearTimeout(timer)
    source?.close()
    source = null
  }
}
