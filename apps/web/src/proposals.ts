// AI 凭据与 AI 提案的展示逻辑（纯函数，可单测）。
// 提案里的文字（店名、商品名、手记）来自 AI 或其他玩家：只能当作文本显示，不能当 HTML。
import type { Action, AgentGrant, Building, GrantScope, Proposal } from './api'
import { kindName } from './events'

/** 计划里一项动作的说明（网页建造计划与 AI 提案共用）。 */
export function describeAction(a: Action): string {
  if (a.type === 'build') return `${kindName(a.kind)}${a.name ? `「${a.name}」` : ''} @ (${a.x}, ${a.y})`
  if (a.type === 'restock') return `补货 ${a.stock} 件`
  if (a.type === 'set_price') return `调价为 ${a.price} 币`
  return `上架「${a.name}」${a.price} 币 × 备货 ${a.stock}`
}

/** 提案卡里的一行：说明与这一项的花费（不花钱的项为 null）。 */
export interface ProposalLine {
  text: string
  cost: number | null
}

/** 提案的种类标题。 */
export function proposalTitle(p: Proposal): string {
  if (p.kind === 'apply') {
    const building = p.payload.actions.some((a) => a.type === 'build' || a.type === 'list')
    return building ? '建造 / 上架' : '经营调整'
  }
  return p.kind === 'buy' ? '购买' : '写手记'
}

/** 手记提案的上下文：正在显示哪座岛、自己的岛，以及查某岛某条岛史说明的函数。 */
export interface NoteContext {
  /** 正在显示的岛。 */
  shownIslandId?: number | null
  /** 玩家自己的岛。 */
  ownIslandId?: number | null
  /** 某岛第 seq 条岛史的说明；没读到该岛岛史时返回 null。 */
  about?: (islandId: number, seq: number) => string | null
}

/**
 * 逐项说明。手记「写给哪件事」只在方案所指的岛正显示、且查得到那条岛史时附上说明，
 * 否则写明是哪座岛的第几条。
 */
export function proposalLines(p: Proposal, ctx: NoteContext = {}): ProposalLine[] {
  switch (p.kind) {
    case 'apply':
      return p.payload.actions.map((a, i) => ({ text: describeAction(a), cost: p.preview.costs[i] ?? null }))
    case 'buy': {
      const v = p.preview
      const shop = v.shopName ? `「${v.shopName}」` : '店里'
      return [{ text: `在 ${v.sellerNickname} 的${shop}买「${v.productName}」× 1`, cost: v.price }]
    }
    case 'note': {
      const { islandId, aboutSeq: seq } = p.payload
      const shown = ctx.shownIslandId === islandId
      const what = shown ? ctx.about?.(islandId, seq) : null
      const place = shown ? '' : ctx.ownIslandId === islandId ? '我的岛' : `岛 #${islandId} `
      return [
        { text: `写给${place}第 ${seq} 条岛史${what ? `：${what}` : ''}`, cost: null },
        { text: p.payload.text, cost: null },
      ]
    }
  }
}

/** 合计花费。 */
export function proposalTotal(p: Proposal): number {
  if (p.kind === 'apply') return p.preview.spent
  if (p.kind === 'buy') return p.preview.price
  return 0
}

/** 确认后余额（按提案时的预演；手记不花钱，即当前余额）。 */
export function proposalBalanceAfter(p: Proposal, balance: number): number {
  return p.kind === 'note' ? balance : p.preview.balanceAfter
}

/** 剩余时间「m:ss」；已到期返回 null。 */
export function countdown(expiresAt: string, nowMs: number): string | null {
  const left = Math.ceil((Date.parse(expiresAt) - nowMs) / 1000)
  if (!Number.isFinite(left) || left <= 0) return null
  const m = Math.floor(left / 60)
  const s = left % 60
  return `${m}:${String(s).padStart(2, '0')}`
}

/** 还没到期的提案。 */
export function unexpired(items: Proposal[], nowMs: number): Proposal[] {
  return items.filter((p) => countdown(p.expiresAt, nowMs) !== null)
}

/** 某岛上待确认的建造提案要建的建筑（地图半透明预览用）。 */
export function proposalBuildings(items: Proposal[], islandId: number | null): Building[] {
  if (islandId == null) return []
  return items.flatMap((p) =>
    p.kind === 'apply' && p.payload.islandId === islandId
      ? p.payload.actions.flatMap((a) => (a.type === 'build' ? [{ kind: a.kind, x: a.x, y: a.y, name: a.name ?? null }] : []))
      : [],
  )
}

/** 确认 / 拒绝失败时给玩家看的原因。 */
export function proposalErrorText(code: string, message: string): string {
  switch (code) {
    case 'PROPOSAL_EXPIRED':
      return '方案已过期，请让 AI 重新提案'
    case 'PROPOSAL_NOT_PENDING':
      return '这个方案已经处理过了'
    case 'PROPOSAL_NOT_FOUND':
      return '找不到这个方案'
    case 'DIGEST_MISMATCH':
      return '方案内容与你看到的不一致，未执行；已刷新列表'
    case 'AGENT_TOKEN_INVALID':
      return '提交这个方案的 AI 凭据已撤销或过期，方案作废'
    case 'STATE_CHANGED':
      return '岛上情况变了，方案未执行；请让 AI 重新提案'
    case 'PRICE_CHANGED':
      return '价格变了，方案未执行；请让 AI 重新提案'
    case 'SOLD_OUT':
      return '已售罄，方案未执行'
    case 'INSUFFICIENT_FUNDS':
      return '余额不足，方案未执行'
    case 'OVER_MAX_SPEND':
      return `花费超过 AI 申报的上限，方案未执行（${message}）`
    default:
      return message
  }
}

export function scopeName(scope: GrantScope): string {
  return scope === 'read' ? '只读' : '读取＋提案'
}

/** 凭据当前状态。 */
export function grantState(g: AgentGrant, nowMs: number): 'active' | 'revoked' | 'expired' {
  if (g.revokedAt) return 'revoked'
  return Date.parse(g.expiresAt) <= nowMs ? 'expired' : 'active'
}

/** UTC ISO 时间 → 本地「MM-DD HH:mm」。 */
export function formatTime(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const p = (n: number) => String(n).padStart(2, '0')
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`
}

/** 有效期选项（小时）。 */
export const TTL_OPTIONS: { hours: number; label: string }[] = [
  { hours: 1, label: '1 小时' },
  { hours: 24, label: '24 小时' },
  { hours: 72, label: '3 天' },
  { hours: 168, label: '7 天' },
]

/** 凭据名称规则与服务端一致：去首尾空白后 1–32 个字符。 */
export const LABEL_MAX = 32
