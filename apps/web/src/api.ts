// 与 town-server 的契约。动作、建筑、事件类型由 Rust 生成（src/generated）。
import type { Action } from './generated/Action'
import type { Building } from './generated/Building'
import type { EventPayload } from './generated/EventPayload'
import type { Listing } from './generated/Listing'

export type { Action, Building, EventPayload, Listing }
export type { Icon } from './generated/Icon'
export type { Kind } from './generated/Kind'

export interface Me {
  player: { id: number; nickname: string }
  member: { balance: number; islandId: number; dailyClaimable: boolean } | null
  worldDay: number
}

export interface Island {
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
  prices: { home: number; tree: number; shop: number; restockUnit: number }
}

export interface IslandSummary {
  id: number
  ownerNickname: string
  shopName: string | null
}

export interface IslandEvent {
  seq: number
  occurredAt: string
  actor: string
  payload: EventPayload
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

async function request<T>(method: string, path: string, body?: unknown, key?: string): Promise<T> {
  const headers: Record<string, string> = {}
  if (body !== undefined) headers['Content-Type'] = 'application/json'
  if (key) headers['Idempotency-Key'] = key
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers,
    credentials: 'same-origin',
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const data = await res.json().catch(() => null)
  if (!res.ok) {
    throw new ApiError(res.status, data?.code ?? 'NETWORK', data?.message ?? `请求失败（${res.status}）`, data?.index ?? null)
  }
  return data as T
}

export const api = {
  me: () => request<Me>('GET', '/me'),
  redeem: (code: string, nickname: string) => request<Me>('POST', '/invites/redeem', { code, nickname }),
  settle: (key: string) => request<{ balance: number; islandId: number }>('POST', '/commands', { type: 'settle' }, key),
  islands: () => request<{ islands: IslandSummary[] }>('GET', '/islands'),
  island: (id: number) => request<Island>('GET', `/islands/${id}`),
  events: (id: number) => request<{ events: IslandEvent[] }>('GET', `/islands/${id}/events`),
  preview: (id: number, actions: Action[]) => request<Preview>('POST', `/islands/${id}/preview`, { actions }),
  apply: (key: string, islandId: number, expectedVersion: number, actions: Action[]) =>
    request<ApplyResult>('POST', '/commands', { type: 'apply', islandId, expectedVersion, actions }, key),
  /** 重试同一笔购买时，键和三个参数都必须原样重发，否则服务端返回 IDEMPOTENCY_CONFLICT。 */
  buy: (key: string, listingId: number, expectedListingVersion: number, expectedPrice: number) =>
    request<BuyResult>('POST', '/commands', { type: 'buy', listingId, expectedListingVersion, expectedPrice }, key),
  claimDaily: (key: string) => request<{ balance: number }>('POST', '/commands', { type: 'claim_daily' }, key),
  inventory: () => request<{ items: InventoryItem[] }>('GET', '/inventory'),
}

/** 新的幂等键。同一次确认的重试必须复用同一个键。 */
export function newKey(): string {
  return crypto.randomUUID()
}
