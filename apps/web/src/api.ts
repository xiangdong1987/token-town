import type { Edit } from './generated/Edit'
import type { Target } from './generated/Target'
import type { Surface } from './generated/Surface'
import type { Tone } from './generated/Tone'
import type { Economy, Sale } from './economy'
import { errorMessage } from './errors'
import { parseArtifactState } from './artifacts'
// 与 town-server 的契约。动作、建筑、事件类型由 Rust 生成（src/generated）。
import type { Action } from './generated/Action'
import type { Building } from './generated/Building'
import type { EventPayload } from './generated/EventPayload'
import type { Kind } from './generated/Kind'
import type { Listing } from './generated/Listing'

export type { Action, Building, EventPayload, Listing }
import type { Icon } from './generated/Icon'
export type { Icon }
export type { Kind }

export interface Me {
  player: { id: number; nickname: string }
  member: { balance: number; islandId: number; dailyClaimable: boolean } | null
  /** 已绑定的 GitHub；未绑定为 null。 */
  github: { login: string } | null
  worldDay: number
}

/** 本服启用的登录方式。 */
export interface Providers {
  github: boolean
  /** 可以不要邀请码、直接用 GitHub 入驻。 */
  openSignup?: boolean
}

export interface Island {
  townName?: string | null
  paving?: Record<string, Surface>
  tones?: Record<string, Tone>
  renamed?: Partial<Record<Target, number>>
  id: number
  owner: { id: number; nickname: string }
  isOwner: boolean
  version: number
  /** 32 行，每行 32 个字符：~ 海，= 河，. 草地 */
  terrain: string[]
  buildings: Building[]
  shop: {
    name: string | null
    x: number
    y: number
    listing: Listing | null
    /** 在售商品的编号与版本；没有商品时为 null。购买时原样带回。 */
    listingId: number | null
    listingVersion: number | null
  } | null
  prices: Record<Kind | 'restockUnit', number>
  /** 岛上的奇观（不含图片）；滚动更新期间的旧服务端不给。 */
  wonders?: Wonder[]
  /** 回放快照才有：第几条事件之后的状态。 */
  replayAtSeq?: number
  /** 回放快照才有，恒为 true：不能据此下任何命令。 */
  readOnly?: boolean
}

/** 奇观的一格：x、y、用图集里第几块。 */
export type WonderCell = [number, number, number]

/** 占多格的作品。removed 只会出现在回放里。 */
export interface Wonder {
  id: number
  title: string
  description: string
  model: string
  pieces: number
  pieceHeight: number
  cells: WonderCell[]
  state: 'live' | 'hidden' | 'removed'
  /** 被下架时的原因，只给岛主。 */
  hiddenReason?: string
}

export const wonderAtlasUrl = (id: number) => `/api/v1/wonders/${id}/atlas.png`

export interface IslandSummary {
  townName?: string | null
  id: number
  ownerNickname: string
  shopName: string | null
  /** 岛上建筑数。 */
  buildings: number
  /** 在售商品；没开店或没上架为 null。 */
  listing: { name: string; icon: Icon; price: number; stock: number } | null
}

/** 玩家写下的文字（留言、手记）。被隐藏或屏蔽时 text 已是占位符、hidden 为 true。 */
export interface ContentRef {
  id: number
  kind: 'note' | 'message'
  author: string
  text: string
  hidden: boolean
}

export interface IslandEvent {
  seq: number
  occurredAt: string
  actor: string
  payload: EventPayload
  /** note_written / message_left 才有。 */
  content?: ContentRef
}

export interface GuestbookItem {
  id: number
  author: string
  text: string
  hidden: boolean
  createdAt: string
}

export interface ChronicleItem {
  eventId: number
  islandId: number
  ownerNickname: string
  type: 'first_home' | 'first_shop' | 'first_sale'
  occurredAt: string
  text: string
}

/** 摘要里一笔还没看过的贡献奖励（只给领奖人本人）。 */
export interface SummaryAward {
  ledgerId: number
  pr: number
  amount: number
}

/** 离线摘要：已读之后别人在自己岛上做的事，外加没看过的贡献奖励。还没入驻时 islandId 为 null。 */
export interface Summary {
  islandId: number | null
  lastReadSeq: number
  currentSeq: number
  counts: Partial<Record<string, number>>
  recent: IslandEvent[]
  /** 旧到新，最多 20 条；滚动更新期间的旧服务端不给。 */
  awards?: SummaryAward[]
  /** 关闭摘要时回传，标记这些奖励已看过。 */
  awardCursor?: number
}

export interface Preview {
  expectedVersion: number
  costs: number[]
  spent: number
  balanceAfter: number
  events: EventPayload[]
}

export interface ApplyResult {
  balance: number
  islandId: number
  version: number
  spent: number
}

export interface BuyResult {
  balance: number
  purchaseId: number
  stock: number
}

/** 背包里的一件纪念品：成交当时的快照。 */
export interface InventoryItem {
  purchaseId: number
  shopName: string
  productName: string
  icon: string
  price: number
  sellerNickname: string
  sellerIslandId: number
  boughtAt: string
}

/** AI 凭据范围：只读，或读取＋提案（提案仍须本人确认）。 */
export type GrantScope = 'read' | 'propose'

/** 一条 AI 凭据（不含令牌）。时间均为 UTC ISO 文本。 */
export interface AgentGrant {
  id: number
  scope: GrantScope
  label: string
  createdAt: string
  expiresAt: string
  revokedAt: string | null
  lastUsedAt: string | null
  /** manual：手动创建；oauth：浏览器授权的远程连接（标签是客户端名）。 */
  kind: 'manual' | 'oauth'
  /** oauth 连接的整体到期时间（30 天，不滑动）；manual 为 null。 */
  connectionExpiresAt: string | null
}

/** 授权页首次查询的结果：参数有误时给回调地址，否则是同意表单所需信息。 */
export type AuthorizeInfo =
  | { redirect: string }
  | { clientName: string; redirectHost: string; defaultScope: GrantScope; nickname: string }

/** 刚创建的凭据：明文令牌只在这里出现一次，不得持久化。 */
export interface NewAgentGrant extends AgentGrant {
  token: string
}

export type ProposalStatus = 'pending' | 'confirmed' | 'rejected' | 'expired' | 'revoked' | 'failed'

/** 购买提案的预览：提案时的商品与价格。 */
export interface BuyProposalPreview {
  listingId: number
  listingVersion: number
  productName: string
  icon: string
  shopName: string | null
  sellerNickname: string
  sellerIslandId: number
  price: number
  balanceAfter: number
}

/** 手记提案的预览：不花钱。 */
export interface RedesignProposalPreview {
  spent: number
  expectedVersion: number
  /** 清理后的改造（改名去掉了首尾空白）。 */
  edit: Edit
  /** 搬迁 / 换色 / 拆除所指的建筑；其余改造为 null。 */
  building: { kind: Kind; name: string | null } | null
}

export interface NoteProposalPreview {
  spent: number
  aboutSeq: number
  text: string
}

/** 作品格式：PNG 为纯 base64，其余为 UTF-8 文本。 */
export type ArtifactFormat = 'png' | 'markdown' | 'html'

/** 公开展出的作品（GET /islands/{id}/artifact）。x、y 是展位工作室的坐标。 */
export interface Artifact {
  title: string
  description: string
  format: ArtifactFormat
  content: string
  x: number
  y: number
}

/** 展位当前状态：revision 从 0 起，发布 / 撤展 / 拆掉最后一栋工作室时递增；空展位 artifact 为 null。 */
export interface ArtifactState {
  revision: number
  artifact: Artifact | null
}

/** 作品提案的预览：展位坐标、字节数、将被替换的旧标题（空展位为 null）。 */
export interface ArtifactProposalPreview {
  x: number
  y: number
  bytes: number
  previousTitle: string | null
}

export interface ArtifactProposalPayload {
  kind: 'artifact'
  islandId: number
  expectedVersion: number
  expectedRevision: number
  title: string
  description: string
  format: ArtifactFormat
  content: string
}

/** 奇观提案的预览：占格数、块数、图集字节数、将被替换的旧标题（不替换为 null）。 */
export interface WonderProposalPreview {
  cells: number
  pieces: number
  bytes: number
  replacesTitle: string | null
}

/** content 是图集 PNG 的纯 base64。 */
export interface WonderProposalPayload {
  kind: 'wonder'
  islandId: number
  title: string
  description: string
  model: string
  pieces: number
  pieceHeight: number
  content: string
  cells: WonderCell[]
  replaces?: number | null
}

interface ProposalBase {
  id: number
  status: ProposalStatus
  islandId: number
  /** 内容摘要；确认时原样带回。 */
  digest: string
  result: unknown
  grant: { id: number; label: string }
  createdAt: string
  expiresAt: string
  decidedAt: string | null
}

export type Proposal = ProposalBase &
  (
    | {
        kind: 'apply'
        payload: { kind: 'apply'; islandId: number; expectedVersion: number; maxSpend: number; actions: Action[] }
        preview: Preview
      }
    | { kind: 'buy'; payload: { kind: 'buy'; listingId: number; expectedPrice: number }; preview: BuyProposalPreview }
    | { kind: 'note'; payload: { kind: 'note'; islandId: number; aboutSeq: number; text: string }; preview: NoteProposalPreview }
    | {
        kind: 'redesign'
        payload: { kind: 'redesign'; islandId: number; expectedVersion: number; edit: Edit }
        preview: RedesignProposalPreview
      }
    | { kind: 'artifact'; payload: ArtifactProposalPayload; preview: ArtifactProposalPreview }
    | { kind: 'wonder'; payload: WonderProposalPayload; preview: WonderProposalPreview }
  )

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    /** 出错动作的序号；整批错误为 null。 */
    readonly index: number | null,
  ) {
    super(message)
  }
}

async function request<T>(method: string, path: string, body?: unknown, key?: string, cache?: RequestCache): Promise<T> {
  const headers: Record<string, string> = {}
  if (body !== undefined) headers['Content-Type'] = 'application/json'
  if (key) headers['Idempotency-Key'] = key
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers,
    credentials: 'same-origin',
    body: body === undefined ? undefined : JSON.stringify(body),
    ...(cache ? { cache } : {}),
  })
  const data = await res.json().catch(() => null)
  if (!res.ok) {
    throw new ApiError(res.status, data?.code ?? 'NETWORK', errorMessage(data?.code ?? 'NETWORK', data?.message, res.status), data?.index ?? null)
  }
  return data as T
}

export const api = {
  me: () => request<Me>('GET', '/me'),
  redeem: (code: string, nickname: string) => request<Me>('POST', '/invites/redeem', { code, nickname }),
  /** 未登录也可查询。 */
  providers: () => request<Providers>('GET', '/auth/providers'),
  /** 兑换运营发的一次性登录链接；失败统一为 401 LOGIN_LINK_INVALID。 */
  redeemLoginLink: (token: string) => request<Me>('POST', '/login-links/redeem', { token }),
  logout: () => request<{ ok: true }>('POST', '/logout'),
  settle: (key: string) => request<{ balance: number; islandId: number }>('POST', '/commands', { type: 'settle' }, key),
  islands: (after?: number) =>
    request<{ islands: IslandSummary[]; next: number | null }>('GET', `/islands${after ? `?after=${after}` : ''}`),
  island: (id: number) => request<Island>('GET', `/islands/${id}`),
  preview: (id: number, actions: Action[]) => request<Preview>('POST', `/islands/${id}/preview`, { actions }),
  apply: (key: string, islandId: number, expectedVersion: number, actions: Action[]) =>
    request<ApplyResult>('POST', '/commands', { type: 'apply', islandId, expectedVersion, actions }, key),
  /** 重试同一笔购买时，键和三个参数都必须原样重发，否则服务端返回 IDEMPOTENCY_CONFLICT。 */
  buy: (key: string, listingId: number, expectedListingVersion: number, expectedPrice: number) =>
    request<BuyResult>('POST', '/commands', { type: 'buy', listingId, expectedListingVersion, expectedPrice }, key),
  redesign: (key: string, islandId: number, expectedVersion: number, edit: Edit) =>
    request<{ version: number }>('POST', '/commands', { type: 'redesign', islandId, expectedVersion, edit }, key),
  economy: (key: string, islandId: number, sale?: Sale) =>
    request<Economy>('POST', '/commands', { type: 'economy', islandId, sale }, key),
  claimDaily: (key: string) => request<{ balance: number }>('POST', '/commands', { type: 'claim_daily' }, key),
  inventory: () => request<{ items: InventoryItem[] }>('GET', '/inventory'),
  /** 第 seq 条事件之后的只读快照。 */
  islandAt: (id: number, seq: number) => request<Island>('GET', `/islands/${id}?atSeq=${seq}`),
  /** 岛史一页（最多 50 条），afterSeq 之后。 */
  eventsAfter: (id: number, afterSeq: number) =>
    request<{ events: IslandEvent[] }>('GET', `/islands/${id}/events?afterSeq=${afterSeq}`),
  /** 签名簿一页（新到旧，最多 50 条）；before 为上一页最后一条的编号。 */
  guestbook: (id: number, before?: number) =>
    request<{ items: GuestbookItem[] }>('GET', `/islands/${id}/guestbook${before ? `?before=${before}` : ''}`),
  /** 世界镇志一页（新到旧，最多 50 条）；before 为上一页最后一条的事件编号。 */
  chronicle: (before?: number) => request<{ items: ChronicleItem[] }>('GET', `/chronicle${before ? `?before=${before}` : ''}`),
  summary: () => request<Summary>('GET', '/me/summary'),
  /** 标记读到第几条（可同时标记贡献奖励看到哪一笔）；只增不减，天然幂等。 */
  markRead: (id: number, seq: number, awardCursor?: number) =>
    request<{ lastSeq: number; awardCursor?: number }>(
      'POST',
      `/islands/${id}/read`,
      awardCursor === undefined ? { seq } : { seq, awardCursor },
    ),
  writeNote: (key: string, islandId: number, aboutSeq: number, text: string) =>
    request<{ contentId: number; version: number }>('POST', '/commands', { type: 'write_note', islandId, aboutSeq, text }, key),
  leaveMessage: (key: string, islandId: number, text: string) =>
    request<{ contentId: number; version: number }>('POST', '/commands', { type: 'leave_message', islandId, text }, key),
  hideMessage: (key: string, contentId: number) =>
    request<{ contentId: number; hidden: true }>('POST', '/commands', { type: 'hide_message', contentId }, key),
  report: (key: string, contentId: number) =>
    request<{ contentId: number; reported: true }>('POST', '/commands', { type: 'report', contentId }, key),
  /** 岛主拆除自己的奇观。 */
  removeWonder: (islandId: number, wonderId: number) =>
    request<unknown>('POST', '/commands', { type: 'remove_wonder', islandId, wonderId }, newKey()),
  /** 举报别人的奇观；重复举报不重复计数。 */
  reportWonder: (wonderId: number) =>
    request<unknown>('POST', '/commands', { type: 'report_wonder', wonderId }, newKey()),
  /** 创建 AI 凭据；返回值里的 token 只此一次。 */
  createGrant: (scope: GrantScope, label: string, ttlHours: number) =>
    request<NewAgentGrant>('POST', '/agent-grants', { scope, label, ttlHours }),
  /** 授权页：校验参数并取同意表单所需信息；400 OAUTH_CLIENT_INVALID 不得跳转。 */
  oauthAuthorize: (query: string) => request<AuthorizeInfo>('GET', `/oauth/authorize?${query}`),
  oauthDecide: (params: Record<string, string>, scope: GrantScope, decision: 'allow' | 'deny') =>
    request<{ redirect: string }>('POST', '/oauth/authorize', { params, scope, decision }),
  grants: () => request<{ items: AgentGrant[] }>('GET', '/agent-grants'),
  revokeGrant: (id: number) => request<AgentGrant>('POST', `/agent-grants/${id}/revoke`),
  /** 仍可确认的提案（最新的在前）。 */
  pendingProposals: () => request<{ items: Proposal[] }>('GET', '/proposals?status=pending'),
  /** 确认：带上网页显示的那份内容的摘要。 */
  confirmProposal: (id: number, digest: string) =>
    request<{ status: 'confirmed'; result: unknown }>('POST', `/proposals/${id}/confirm`, { digest }),
  rejectProposal: (id: number) => request<{ status: string }>('POST', `/proposals/${id}/reject`),
  /** 岛上当前展出的作品；不经浏览器缓存。响应形状不对按读取失败处理。 */
  artifact: async (islandId: number) =>
    parseArtifactState(await request<unknown>('GET', `/islands/${islandId}/artifact`, undefined, undefined, 'no-store')),
  /** 岛主撤展；expectedRevision 为网页显示的版本。 */
  withdrawArtifact: async (islandId: number, expectedRevision: number) =>
    parseArtifactState(
      await request<unknown>('POST', `/islands/${islandId}/artifact/withdraw`, { expectedRevision }, undefined, 'no-store'),
    ),
}

/** 一页岛史的条数上限（与服务端一致）。 */
export const EVENTS_PAGE = 50
/** 签名簿、镇志一页的条数上限（与服务端一致）。 */
export const LIST_PAGE = 50

/** 一次最多往后读多少页岛史（50 × 200 = 10000 条）。 */
export const MAX_EVENT_PAGES = 200

/**
 * 从 afterSeq 之后按页往后读，直到某页不满。读满 maxPages 页仍未读完时 truncated 为真。
 * fetchPage 可替换，便于测试。
 */
export async function pageEvents(
  fetchPage: (afterSeq: number) => Promise<IslandEvent[]>,
  afterSeq: number,
  maxPages = MAX_EVENT_PAGES,
): Promise<{ events: IslandEvent[]; truncated: boolean }> {
  const all: IslandEvent[] = []
  let after = afterSeq
  for (let page = 0; page < maxPages; page++) {
    const batch = await fetchPage(after)
    all.push(...batch)
    if (batch.length < EVENTS_PAGE) return { events: all, truncated: false }
    after = batch[batch.length - 1].seq
  }
  return { events: all, truncated: true }
}

/** 读某岛 afterSeq 之后的岛史（0 = 整部）。 */
export function eventsSince(id: number, afterSeq: number) {
  return pageEvents(async (after) => (await api.eventsAfter(id, after)).events, afterSeq)
}

/** 文本规则与服务端一致：去首尾空白后按字符（码点）计数。 */
export function textLength(text: string): number {
  return [...text.trim()].length
}

/** 新的幂等键。同一次确认的重试必须复用同一个键。 */
export function newKey(): string {
  return crypto.randomUUID()
}
