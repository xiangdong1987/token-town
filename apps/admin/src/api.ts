// 运营后台接口 /admin/v1。身份只靠 town_admin Cookie（Path=/admin、HttpOnly），前端不保存任何令牌。

export type Role = 'viewer' | 'operator'

export interface AdminMe {
  id: number
  username: string
  role: Role
}

export interface DailyFlow {
  day: string
  issued: number
  sunk: number
  byReason: Record<string, number>
  trades: number
  tradeVolume: number
}

export interface Overview {
  members: number
  frozenMembers: number
  totalCoins: number
  ledgerTotal: number
  reconciled: boolean
  days: number
  daily: DailyFlow[]
}

export interface Member {
  id: number
  nickname: string
  balance: number
  frozen: boolean
  joinedAt: string
  frozenReason?: string | null
  purchases?: number
  sales?: number
}

export interface LedgerEntry {
  id: number
  delta: number
  reason: string
  balanceAfter: number
  commandId: number | null
  adminActionId: number | null
  createdAt: string
}

export interface AdminAction {
  id: number
  admin: string
  action: string
  playerId: number | null
  nickname: string | null
  reason: string
  payload: Record<string, unknown>
  createdAt: string
}

export type ActionRequest =
  | { type: 'freeze' | 'unfreeze'; playerId: number; reason: string }
  | { type: 'adjust'; playerId: number; amount: number; reason: string }
  | { type: 'takedown' | 'restore'; wonderId: number; reason: string }

export type WonderFilter = 'all' | 'reported' | 'hidden'

export interface Wonder {
  id: number
  islandId: number
  owner: { id: number; nickname: string }
  title: string
  description: string
  model: string
  pieces: number
  cells: number
  /** 举报过它的不同玩家数。 */
  reports: number
  state: 'live' | 'hidden' | 'removed'
  hiddenReason: string | null
  reviewed: boolean
  createdAt: string
  removedAt: string | null
  /** 已拆除的奇观：效果图在这个时间删除。 */
  purgeAfter: string | null
}

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message)
  }
}

const BASE = '/admin/v1'

async function request<T>(method: string, path: string, body?: unknown, key?: string): Promise<T> {
  const headers: Record<string, string> = {}
  if (body !== undefined) headers['Content-Type'] = 'application/json'
  if (key) headers['Idempotency-Key'] = key
  const res = await fetch(BASE + path, {
    method,
    headers,
    credentials: 'same-origin',
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const text = await res.text()
  const data = text ? JSON.parse(text) : null
  if (!res.ok) {
    throw new ApiError(res.status, data?.code ?? 'HTTP_' + res.status, data?.message ?? res.statusText)
  }
  return data as T
}

export const api = {
  me: () => request<AdminMe>('GET', '/me'),
  login: (username: string, password: string, code: string) =>
    request<AdminMe>('POST', '/login', { username, password, code }),
  /** GitHub 回调之后：凭登录票（cookie）加验证码登录。 */
  loginGithub: (code: string) => request<AdminMe>('POST', '/login/github', { code }),
  loginMethods: () => request<{ github: boolean }>('GET', '/login/methods'),
  logout: () => request<{ ok: boolean }>('POST', '/logout'),
  overview: (days = 14) => request<Overview>('GET', `/overview?days=${days}`),
  members: (q: string) =>
    request<{ members: Member[] }>('GET', `/members?q=${encodeURIComponent(q)}`),
  member: (id: number) => request<Member>('GET', `/members/${id}`),
  ledger: (id: number, before?: number) =>
    request<{ entries: LedgerEntry[]; nextBefore: number | null }>(
      'GET',
      `/members/${id}/ledger${before ? `?before=${before}` : ''}`,
    ),
  actions: (playerId?: number, before?: number) => {
    const q = new URLSearchParams()
    if (playerId) q.set('playerId', String(playerId))
    if (before) q.set('before', String(before))
    const s = q.toString()
    return request<{ actions: AdminAction[]; nextBefore: number | null }>(
      'GET',
      `/actions${s ? `?${s}` : ''}`,
    )
  },
  wonders: (filter: WonderFilter, before?: number) =>
    request<{ wonders: Wonder[]; nextBefore: number | null }>(
      'GET',
      `/wonders?filter=${filter}${before ? `&before=${before}` : ''}`,
    ),
  act: (body: ActionRequest, key: string) => request<AdminAction>('POST', '/actions', body, key),
}

/** 奇观拼好的效果图；图片删除后这个地址返回 404。 */
export function wonderPreviewUrl(id: number): string {
  return `${BASE}/wonders/${id}/preview.png`
}

// 已拆除的行 state 恒为 removed，是否下架看 hiddenReason（下架时且仅下架时非空）。

/** 能下架：运营没下过架（拆掉的也算）。被举报自动隐藏（未复核）的也算，下架即确认。 */
export function canTakedown(w: Pick<Wonder, 'hiddenReason' | 'reviewed'>): boolean {
  return w.hiddenReason === null || !w.reviewed
}

export function canRestore(w: Pick<Wonder, 'hiddenReason'>): boolean {
  return w.hiddenReason !== null
}

/** 列表里的状态文字；拆掉又下架过的两样都写。 */
export function wonderStateLabel(w: Pick<Wonder, 'state' | 'hiddenReason' | 'reviewed'>): string {
  const hidden = w.hiddenReason === null ? '' : w.reviewed ? '已下架' : '自动隐藏，待处理'
  if (w.state === 'removed') return hidden ? `已拆除 · ${hidden}` : '已拆除'
  return hidden || '展出中'
}

/** 效果图加载失败时显示什么：只有按这行记录图片应已删除时才说已删除。 */
export function previewError(w: Pick<Wonder, 'state' | 'purgeAfter'>, now = Date.now()): string {
  const gone = w.state === 'removed' && (!w.purgeAfter || Date.parse(w.purgeAfter) <= now)
  return gone ? '图片已删除' : '加载失败'
}

/** 发起 GitHub 登录的地址（回调后回到 /admin/?auth=…）。 */
export const GITHUB_LOGIN_URL = '/auth/github/start?intent=admin'

const AUTH_NOTICES: Record<string, string> = {
  ADMIN_GITHUB_NOT_LINKED: '这个 GitHub 账号没有绑定运营账号',
  AUTH_STATE_INVALID: 'GitHub 登录已过期，请重新点一次',
  GITHUB_FAILED: 'GitHub 授权没有完成',
}

/** GitHub 回调带回的结果码（地址栏 `auth=`）对应的错误提示；不是错误时返回 null。 */
export function authNotice(code: string | null): string | null {
  return (code && AUTH_NOTICES[code]) ?? null
}

/** 一次处置一个幂等键：网络重试用同一个键，不会重复执行。 */
export function newKey(): string {
  return crypto.randomUUID()
}

const REASONS: Record<string, string> = {
  settle: '入驻启动金',
  daily: '每日委托',
  build: '建设与备货',
  purchase: '购买',
  sale: '售出',
  admin_adjust: '运营调整',
  pr_award: '贡献奖励',
}

export function reasonLabel(reason: string): string {
  return REASONS[reason] ?? reason
}

const ACTIONS: Record<string, string> = {
  freeze: '冻结',
  unfreeze: '解冻',
  adjust: '调整单',
  takedown: '撤下作品',
  restore: '恢复作品',
  set_param: '参数配置',
  award: '贡献奖励',
}

export function actionLabel(action: string): string {
  return ACTIONS[action] ?? action
}

/** 处置涉及的金额（调整单、发奖），带符号；其他处置为空。 */
export function actionAmount(a: Pick<AdminAction, 'action' | 'payload'>): string {
  return a.action === 'adjust' || a.action === 'award' ? signed(Number(a.payload.amount)) : ''
}

export const MAX_ADJUST = 100_000

/** 校验调整单输入，返回错误提示；可以提交时返回 null。 */
export function adjustError(amountText: string, reason: string, balance: number): string | null {
  if (!/^[+-]?\d+$/.test(amountText.trim())) return '金额须为整数，正数补发、负数扣回'
  const amount = Number(amountText.trim())
  if (amount === 0 || Math.abs(amount) > MAX_ADJUST) return `金额须非零，绝对值不超过 ${MAX_ADJUST}`
  if (balance + amount < 0) return `当前余额 ${balance}，扣回后会变成负数`
  if (!reason.trim()) return '请写明原因'
  if ([...reason.trim()].length > 500) return '原因最多 500 字'
  return null
}

/** UTC 时间戳显示成本地时间（到分钟）。 */
export function formatTime(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`
}

export function signed(n: number): string {
  return n > 0 ? `+${n}` : String(n)
}
