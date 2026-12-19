import { describeEdit } from './design'
import type { EventPayload, IslandEvent, Kind } from './api'

const KIND_NAMES: Record<Kind, string> = {
  home: '住宅', tree: '树', shop: '店铺',
  windmill: '风车', barn: '谷仓', greenhouse: '温室', clocktower: '钟楼', well: '水井', gazebo: '凉亭', bench: '长椅', lamp: '路灯', planter: '花箱',
  desk: '电脑桌', studio: '工作室', fountain: '喷泉', fruitstall: '水果摊', mailbox: '邮筒', maple: '红枫', signpost: '路牌', mushrooms: '蘑菇丛',
  lighthouse: '灯塔', boathouse: '渔屋', fishstall: '鱼摊', fishcrate: '鱼箱', lifebuoy: '救生圈',
}

export function kindName(kind: Kind): string {
  return KIND_NAMES[kind]
}

/** 岛史的一行说明。 */
export function describeEvent(e: EventPayload): string {
  switch (e.type) {
    case 'redesigned': return describeEdit(e.edit)
    case 'settled':
      return `${e.nickname} 入驻小岛，获得 ${e.balance} 币`
    case 'built':
      return `在 (${e.x}, ${e.y}) 建了${kindName(e.kind)}${e.name ? `「${e.name}」` : ''}`
    case 'shop_opened':
      return `「${e.name}」开张`
    case 'listed':
      return `上架「${e.name}」，单价 ${e.price} 币，备货 ${e.stock} 件`
    case 'restocked':
      return `补货 ${e.added} 件，库存 ${e.stock} 件`
    case 'price_changed':
      return `调价：${e.from} 币 → ${e.to} 币`
    case 'npc_sale':
      return `居民买走了 ${e.quantity} 件，收入 ${e.quantity * e.price} 币，余 ${e.stock} 件`
    case 'sold':
      return `${e.buyer} 买走了「${e.name}」，收入 ${e.price} 币`
    case 'bought':
      return `在「${e.shop}」买了「${e.name}」，花费 ${e.price} 币`
    case 'note_written':
      return `为第 ${e.about_seq} 条写了一段手记`
    case 'message_left':
      return '签名簿收到一条留言'
  }
}

/** 回放可选的节点：「某事之后」= 那条事件的序号。 */
export interface ReplayNode {
  seq: number
  label: string
}

/**
 * 岛史里值得回看的时间点：建造前（第一次建造的前一条）、第一座住宅、开张、上架、每笔成交、
 * 补货、调价之后。按序号从旧到新。
 */
export function replayNodes(events: IslandEvent[]): ReplayNode[] {
  const nodes: ReplayNode[] = []
  const firstBuilt = events.find((e) => e.payload.type === 'built')
  if (firstBuilt && firstBuilt.seq > 1) nodes.push({ seq: firstBuilt.seq - 1, label: '建造前' })
  let homes = 0
  let sales = 0
  for (const e of events) {
    const p = e.payload
    switch (p.type) {
      case 'redesigned':
        nodes.push({ seq: e.seq, label: describeEdit(p.edit) + '后' })
        break
      case 'built':
        if (p.kind === 'home' && ++homes === 1) nodes.push({ seq: e.seq, label: '第一座住宅建成后' })
        break
      case 'shop_opened':
        nodes.push({ seq: e.seq, label: `「${p.name}」开张后` })
        break
      case 'listed':
        nodes.push({ seq: e.seq, label: `上架「${p.name}」后` })
        break
      case 'npc_sale':
        nodes.push({ seq: e.seq, label: `居民购买 ${p.quantity} 件后` })
        break
      case 'sold':
        sales++
        nodes.push({ seq: e.seq, label: `第 ${sales} 笔成交后（${p.buyer}）` })
        break
      case 'restocked':
        nodes.push({ seq: e.seq, label: `补货 ${p.added} 件后` })
        break
      case 'price_changed':
        nodes.push({ seq: e.seq, label: `调价为 ${p.to} 币后` })
        break
    }
  }
  return nodes
}

/** 背包纪念品对应的那条卖出事件（按 purchase_id）。 */
export function findSoldSeq(events: IslandEvent[], purchaseId: number): number | null {
  const e = events.find((e) => e.payload.type === 'sold' && e.payload.purchase_id === purchaseId)
  return e ? e.seq : null
}

/** 岛史的一行：事件本身，加上岛主为它写的手记。 */
export interface HistoryRow {
  event: IslandEvent
  notes: IslandEvent[]
}

/**
 * 把手记挂到它所写的那条事件下面；所写事件不在列表里的手记单独成行。
 * 顺序保持岛史原序。
 */
export function historyRows(events: IslandEvent[]): HistoryRow[] {
  const shown = new Set(events.filter((e) => e.payload.type !== 'note_written').map((e) => e.seq))
  const notes = new Map<number, IslandEvent[]>()
  const rows: HistoryRow[] = []
  for (const e of events) {
    if (e.payload.type === 'note_written' && shown.has(e.payload.about_seq)) {
      const list = notes.get(e.payload.about_seq) ?? []
      list.push(e)
      notes.set(e.payload.about_seq, list)
    }
  }
  for (const e of events) {
    if (e.payload.type === 'note_written' && shown.has(e.payload.about_seq)) continue
    rows.push({ event: e, notes: notes.get(e.seq) ?? [] })
  }
  return rows
}

const COUNT_LABELS: [string, (n: number) => string][] = [
  ['sold', (n) => `卖出 ${n} 件`],
  ['message_left', (n) => `收到 ${n} 条留言`],
]

/** 离线摘要的计数说明：卖出、留言在前，其余类型合并为「其他动静」。 */
export function summaryLines(counts: Partial<Record<string, number>>): string[] {
  const lines: string[] = []
  for (const [type, label] of COUNT_LABELS) {
    const n = counts[type]
    if (n) lines.push(label(n))
  }
  const known = new Set(COUNT_LABELS.map(([t]) => t))
  const other = Object.entries(counts).reduce((sum, [t, n]) => (known.has(t) ? sum : sum + (n ?? 0)), 0)
  if (other) lines.push(`其他动静 ${other} 条`)
  return lines
}
