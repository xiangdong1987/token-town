import { describeEdit } from './design'
import { kindLabel } from './labels'
import { t } from './i18n'
import type { EventPayload, IslandEvent, Kind } from './api'

export function kindName(kind: Kind): string {
  return kindLabel(kind)
}

/** 奇观事件的标题由服务端在岛史里附带，生成的事件类型里没有。 */
function wonderTitle(e: EventPayload): string | undefined {
  return (e as { title?: string }).title
}

/** 岛史的一行说明。 */
export function describeEvent(e: EventPayload): string {
  switch (e.type) {
    case 'redesigned': return describeEdit(e.edit)
    case 'settled':
      return t('history.settled', { nickname: e.nickname, balance: e.balance })
    case 'built':
      return t(e.name ? 'history.builtNamed' : 'history.built', { x: e.x, y: e.y, kind: kindName(e.kind), name: e.name ?? '' })
    case 'shop_opened':
      return t('history.shopOpened', { name: e.name })
    case 'listed':
      return t('history.listed', { name: e.name, price: e.price, stock: e.stock })
    case 'restocked':
      return t('history.restocked', { added: e.added, stock: e.stock })
    case 'price_changed':
      return t('history.priceChanged', { from: e.from, to: e.to })
    case 'npc_sale':
      return t('history.npcSale', { quantity: e.quantity, income: e.quantity * e.price, stock: e.stock })
    case 'sold':
      return t('history.sold', { buyer: e.buyer, name: e.name, price: e.price })
    case 'bought':
      return t('history.bought', { shop: e.shop, name: e.name, price: e.price })
    case 'note_written':
      return t('history.noteWritten', { seq: e.about_seq })
    case 'message_left':
      return t('history.messageLeft')
    case 'wonder_placed': {
      const title = wonderTitle(e)
      return title ? t('history.wonderPlacedTitled', { title }) : t('history.wonderPlaced')
    }
    case 'wonder_removed': {
      const title = wonderTitle(e)
      return title ? t('history.wonderRemovedTitled', { title }) : t('history.wonderRemoved')
    }
  }
}

/** 回放可选的节点：「某事之后」= 那条事件的序号。 */
export interface ReplayNode {
  seq: number
  label: string
}

/**
 * 岛史里值得回看的时间点：建造前（第一次建造的前一条）、第一座住宅、开张、上架、每笔成交、
 * 补货、调价、奇观建成和拆除之后。按序号从旧到新。
 */
export function replayNodes(events: IslandEvent[]): ReplayNode[] {
  const nodes: ReplayNode[] = []
  const firstBuilt = events.find((e) => e.payload.type === 'built')
  if (firstBuilt && firstBuilt.seq > 1) nodes.push({ seq: firstBuilt.seq - 1, label: t('history.beforeBuild') })
  let homes = 0
  let sales = 0
  for (const e of events) {
    const p = e.payload
    switch (p.type) {
      case 'redesigned':
        nodes.push({ seq: e.seq, label: t('history.afterEdit', { edit: describeEdit(p.edit) }) })
        break
      case 'built':
        if (p.kind === 'home' && ++homes === 1) nodes.push({ seq: e.seq, label: t('history.afterFirstHome') })
        break
      case 'shop_opened':
        nodes.push({ seq: e.seq, label: t('history.afterOpened', { name: p.name }) })
        break
      case 'listed':
        nodes.push({ seq: e.seq, label: t('history.afterListed', { name: p.name }) })
        break
      case 'npc_sale':
        nodes.push({ seq: e.seq, label: t('history.afterNpcSale', { quantity: p.quantity }) })
        break
      case 'sold':
        sales++
        nodes.push({ seq: e.seq, label: t('history.afterSale', { n: sales, buyer: p.buyer }) })
        break
      case 'restocked':
        nodes.push({ seq: e.seq, label: t('history.afterRestock', { added: p.added }) })
        break
      case 'price_changed':
        nodes.push({ seq: e.seq, label: t('history.afterPrice', { to: p.to }) })
        break
      case 'wonder_placed':
      case 'wonder_removed':
        nodes.push({ seq: e.seq, label: t('history.afterEdit', { edit: describeEvent(p) }) })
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
  ['sold', (n) => t('history.countSold', { n })],
  ['message_left', (n) => t('history.countMessages', { n })],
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
  if (other) lines.push(t('history.countOther', { n: other }))
  return lines
}
