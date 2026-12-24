// AI 凭据与 AI 提案的展示逻辑（纯函数，可单测）。
// 提案里的文字（店名、商品名、手记）来自 AI 或其他玩家：只能当作文本显示，不能当 HTML。
import type { Action, AgentGrant, ArtifactFormat, Building, GrantScope, Proposal } from './api'
import { formatBytes } from './artifacts'
import { describeEdit } from './design'
import { errorMessage } from './errors'
import { kindName } from './events'
import { locale, t } from './i18n'
import type { MessageKey } from './locales'

/** 计划里一项动作的说明（网页建造计划与 AI 提案共用）。 */
export function describeAction(a: Action): string {
  if (a.type === 'build') {
    const what = a.name ? t('proposals.buildNamed', { kind: kindName(a.kind), name: a.name }) : kindName(a.kind)
    return `${what} @ (${a.x}, ${a.y})`
  }
  if (a.type === 'restock') return t('proposals.restock', { stock: a.stock })
  if (a.type === 'set_price') return t('proposals.setPrice', { price: a.price })
  return t('proposals.list', { name: a.name, price: a.price, stock: a.stock })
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
    return building ? t('proposals.titleBuild') : t('proposals.titleManage')
  }
  if (p.kind === 'redesign') return t('proposals.titleRedesign')
  if (p.kind === 'artifact') return t('proposals.titleArtifact')
  if (p.kind === 'wonder') return t('proposals.titleWonder', { title: p.payload.title })
  return p.kind === 'buy' ? t('proposals.titleBuy') : t('proposals.titleNote')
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
      const text = v.shopName
        ? t('proposals.buyAtShop', { seller: v.sellerNickname, shop: v.shopName, product: v.productName })
        : t('proposals.buyNoShop', { seller: v.sellerNickname, product: v.productName })
      return [{ text, cost: v.price }]
    }
    case 'note': {
      const { islandId, aboutSeq: seq } = p.payload
      const shown = ctx.shownIslandId === islandId
      const what = shown ? ctx.about?.(islandId, seq) : null
      const base = shown
        ? t('proposals.noteHere', { seq })
        : ctx.ownIslandId === islandId
          ? t('proposals.noteOwn', { seq })
          : t('proposals.noteIsland', { island: islandId, seq })
      return [
        { text: what ? t('proposals.noteAbout', { base, what }) : base, cost: null },
        { text: p.preview.text, cost: null },
      ]
    }
    case 'redesign': {
      const text = describeEdit(p.preview.edit)
      const b = p.preview.building
      if (!b) return [{ text, cost: null }]
      const what = b.name ? t('proposals.buildNamed', { kind: kindName(b.kind), name: b.name }) : kindName(b.kind)
      return [{ text: t('proposals.redesignOn', { what, edit: text }), cost: null }]
    }
    case 'artifact': {
      // 只列标题、类型、大小、位置；正文在作品卡里按格式安全显示
      const { title, format } = p.payload
      const v = p.preview
      const lines: ProposalLine[] = [
        { text: t('proposals.artifactWhat', { title, format: formatName(format), size: formatBytes(v.bytes) }), cost: null },
        { text: t('proposals.artifactAt', { kind: kindName('studio'), x: v.x, y: v.y }), cost: null },
      ]
      lines.push({
        text: v.previousTitle ? t('proposals.artifactReplaces', { title: v.previousTitle }) : t('proposals.artifactFirst'),
        cost: null,
      })
      return lines
    }
    case 'wonder': {
      const v = p.preview
      const texts = [t('proposals.wonderSize', { pieces: v.pieces, cells: v.cells })]
      // 标题和简介确认后会公开，岛主确认前都要看得到
      const description = p.payload.description.trim()
      if (description) texts.push(description)
      texts.push(t('proposals.wonderFree'))
      if (p.payload.model) texts.push(t('proposals.wonderModel', { model: p.payload.model }))
      if (v.replacesTitle) texts.push(t('proposals.wonderReplaces', { replacesTitle: v.replacesTitle }))
      return texts.map((text) => ({ text, cost: null }))
    }
  }
}

/** 作品格式的名称。 */
export function formatName(f: ArtifactFormat): string {
  return f === 'png' ? t('artifacts.formatPng') : f === 'markdown' ? t('artifacts.formatMarkdown') : t('artifacts.formatHtml')
}

/** 某岛上待确认的作品提案（最新的在前）。 */
export function artifactDrafts(items: Proposal[], islandId: number | null): Extract<Proposal, { kind: 'artifact' }>[] {
  if (islandId == null) return []
  return items
    .filter((p): p is Extract<Proposal, { kind: 'artifact' }> => p.kind === 'artifact' && p.payload.islandId === islandId)
    .sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt) || b.id - a.id)
}

/** 合计花费。 */
export function proposalTotal(p: Proposal): number {
  if (p.kind === 'apply') return p.preview.spent
  if (p.kind === 'buy') return p.preview.price
  // 改造、手记、作品、奇观都不花钱
  return 0
}

/** 确认后余额：当前余额减合计（花费由版本 / 价格校验保证不变；可能为负，表示余额不足）。 */
export function proposalBalanceAfter(p: Proposal, balance: number): number {
  return balance - proposalTotal(p)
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
  if (code === 'OVER_MAX_SPEND') return t('proposals.errOverMax', { detail: message })
  // 其余错误码（例如改造的 RENAME_LIMIT）与网页操作同一套文案：中文用服务端原文，英文按错误码翻译。
  return Object.hasOwn(PROPOSAL_ERRORS, code) ? t(PROPOSAL_ERRORS[code]) : errorMessage(code, message, 0)
}

const PROPOSAL_ERRORS: Record<string, MessageKey> = {
  PROPOSAL_EXPIRED: 'proposals.errExpired',
  PROPOSAL_NOT_PENDING: 'proposals.errNotPending',
  PROPOSAL_NOT_FOUND: 'proposals.errNotFound',
  DIGEST_MISMATCH: 'proposals.errDigest',
  AGENT_TOKEN_INVALID: 'proposals.errToken',
  STATE_CHANGED: 'proposals.errState',
  PRICE_CHANGED: 'proposals.errPrice',
  SOLD_OUT: 'proposals.errSoldOut',
  INSUFFICIENT_FUNDS: 'proposals.errFunds',
  OCCUPIED: 'proposals.errOccupied',
  WONDER_LIMIT: 'proposals.errWonderLimit',
  WONDERS_CLOSED: 'proposals.errWondersClosed',
  INVALID_WONDER: 'proposals.errInvalidWonder',
}

export function scopeName(scope: GrantScope): string {
  return scope === 'read' ? t('proposals.scopeRead') : t('proposals.scopePropose')
}

/** 凭据当前状态。 */
export function grantState(g: AgentGrant, nowMs: number): 'active' | 'revoked' | 'expired' {
  if (g.revokedAt) return 'revoked'
  // 授权连接的访问令牌每 24 小时轮换，有效期看整条连接的到期时间
  return Date.parse(g.connectionExpiresAt ?? g.expiresAt) <= nowMs ? 'expired' : 'active'
}

const MONTHS_EN = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

/** UTC ISO 时间 → 本地「MM-DD HH:mm」（英文为「Dec 19, 08:05」）。 */
export function formatTime(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const p = (n: number) => String(n).padStart(2, '0')
  const hm = `${p(d.getHours())}:${p(d.getMinutes())}`
  if (locale.value === 'en') return `${MONTHS_EN[d.getMonth()]} ${d.getDate()}, ${hm}`
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${hm}`
}

/** UTC ISO 时间 → 本地「MM-DD」（英文为「Jan 18」）。 */
export function formatDate(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  if (locale.value === 'en') return `${MONTHS_EN[d.getMonth()]} ${d.getDate()}`
  const p = (n: number) => String(n).padStart(2, '0')
  return `${p(d.getMonth() + 1)}-${p(d.getDate())}`
}

/** 有效期选项（小时）；label 每次读取时按当前语言取词条。 */
function ttlOption(hours: number, key: MessageKey): { readonly hours: number; readonly label: string } {
  return {
    hours,
    get label() {
      return t(key)
    },
  }
}
export const TTL_OPTIONS: { readonly hours: number; readonly label: string }[] = [
  ttlOption(1, 'proposals.ttl1h'),
  ttlOption(24, 'proposals.ttl24h'),
  ttlOption(72, 'proposals.ttl3d'),
  ttlOption(168, 'proposals.ttl7d'),
]

/** 凭据名称规则与服务端一致：去首尾空白后 1–32 个字符。 */
export const LABEL_MAX = 32
