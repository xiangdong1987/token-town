import { describe, expect, it } from 'vitest'
import type { AgentGrant, Proposal } from './api'
import { setLocale } from './i18n'
import {
  countdown,
  describeAction,
  formatDate,
  formatTime,
  grantState,
  proposalBalanceAfter,
  proposalBuildings,
  proposalErrorText,
  proposalLines,
  proposalTitle,
  proposalTotal,
  scopeName,
  unexpired,
  TTL_OPTIONS,
} from './proposals'

const base = {
  id: 1,
  status: 'pending' as const,
  islandId: 7,
  digest: 'ab',
  result: null,
  grant: { id: 2, label: 'Claude' },
  createdAt: '2026-12-19T10:00:00Z',
  expiresAt: '2026-12-19T10:05:00Z',
  decidedAt: null,
}

const apply: Proposal = {
  ...base,
  kind: 'apply',
  payload: {
    kind: 'apply',
    islandId: 7,
    expectedVersion: 3,
    maxSpend: 30,
    actions: [
      { type: 'build', kind: 'shop', x: 4, y: 5, name: '<b>猫咖</b>', ref: 's' },
      { type: 'list', shopRef: 's', name: '拿铁', description: '', icon: 'coffee', price: 6, stock: 3 },
      { type: 'build', kind: 'tree', x: 1, y: 2 },
    ],
  },
  preview: { expectedVersion: 3, costs: [20, 0, 2], spent: 22, balanceAfter: 8, events: [] },
}

const buy: Proposal = {
  ...base,
  id: 2,
  kind: 'buy',
  payload: { kind: 'buy', listingId: 5, expectedPrice: 6 },
  preview: {
    listingId: 5,
    listingVersion: 1,
    productName: '拿铁',
    icon: 'coffee',
    shopName: '猫咖',
    sellerNickname: '阿福',
    sellerIslandId: 9,
    price: 6,
    balanceAfter: 24,
  },
}

const note: Proposal = {
  ...base,
  id: 3,
  kind: 'note',
  payload: { kind: 'note', islandId: 7, aboutSeq: 4, text: '开张那天下着雨' },
  preview: { spent: 0, aboutSeq: 4, text: '开张那天下着雨' },
}

const redesign: Proposal = {
  ...base,
  id: 4,
  kind: 'redesign',
  payload: { kind: 'redesign', islandId: 7, expectedVersion: 3, edit: { type: 'move', x: 4, y: 5, to: [6, 7] } },
  preview: {
    spent: 0,
    expectedVersion: 3,
    edit: { type: 'move', x: 4, y: 5, to: [6, 7] },
    building: { kind: 'shop', name: '<b>猫咖</b>' },
  },
}

describe('proposal 展示', () => {
  it('建造提案逐项列出地块、商品与花费，文字原样保留', () => {
    expect(proposalTitle(apply)).toBe('建造 / 上架')
    expect(proposalLines(apply)).toEqual([
      { text: '店铺「<b>猫咖</b>」 @ (4, 5)', cost: 20 },
      { text: '上架「拿铁」6 币 × 备货 3', cost: 0 },
      { text: '树 @ (1, 2)', cost: 2 },
    ])
    expect(proposalTotal(apply)).toBe(22)
    expect(proposalBalanceAfter(apply, 30)).toBe(8)
    // 用当前余额算，不用提案时的预演（余额变了也跟着变；不够时为负）
    expect(proposalBalanceAfter(apply, 50)).toBe(28)
    expect(proposalBalanceAfter(apply, 10)).toBe(-12)
  })

  it('只有补货 / 调价时标题是经营调整', () => {
    const p = { ...apply, payload: { ...apply.payload, actions: [{ type: 'restock', stock: 2 } as const, { type: 'set_price', price: 9 } as const] } }
    expect(proposalTitle(p as Proposal)).toBe('经营调整')
    expect(proposalLines(p as Proposal).map((l) => l.text)).toEqual(['补货 2 件', '调价为 9 币'])
  })

  it('购买提案写明卖家、店、商品与价格', () => {
    expect(proposalTitle(buy)).toBe('购买')
    expect(proposalLines(buy)).toEqual([{ text: '在 阿福 的「猫咖」买「拿铁」× 1', cost: 6 }])
    expect(proposalTotal(buy)).toBe(6)
    expect(proposalBalanceAfter(buy, 30)).toBe(24)
  })

  it('手记提案显示写给哪条岛史与正文，不花钱', () => {
    expect(proposalLines(note, { shownIslandId: 7 })).toEqual([
      { text: '写给第 4 条岛史', cost: null },
      { text: '开张那天下着雨', cost: null },
    ])
    const about = (island: number, seq: number) => (island === 7 && seq === 4 ? '「猫咖」开张' : '别的岛的事')
    expect(proposalLines(note, { shownIslandId: 7, ownIslandId: 7, about })[0].text).toBe('写给第 4 条岛史：「猫咖」开张')
  })

  it('手记方案所指的岛不在显示时，不借用当前岛的岛史说明', () => {
    const about = () => '当前岛第 4 条'
    expect(proposalLines(note, { shownIslandId: 9, ownIslandId: 7, about })[0].text).toBe('写给我的岛第 4 条岛史')
    expect(proposalLines(note, { shownIslandId: 9, ownIslandId: 3, about })[0].text).toBe('写给岛 #7 第 4 条岛史')
    // 正显示该岛但岛史还没读到
    expect(proposalLines(note, { shownIslandId: 7, about: () => null })[0].text).toBe('写给第 4 条岛史')
    expect(proposalTotal(note)).toBe(0)
    expect(proposalBalanceAfter(note, 30)).toBe(30)
  })

  it('改造提案写明改哪座建筑、怎么改，不花钱', () => {
    expect(proposalTitle(redesign)).toBe('布局改造')
    expect(proposalLines(redesign)).toEqual([{ text: '店铺「<b>猫咖</b>」：搬迁建筑 (4,5) → (6,7)', cost: null }])
    expect(proposalTotal(redesign)).toBe(0)
    expect(proposalBalanceAfter(redesign, 30)).toBe(30)
    // 不指向建筑的改造只显示改造本身（用预览里清理过的名称）
    const rename = {
      ...redesign,
      payload: { ...redesign.payload, edit: { type: 'rename', target: 'town', name: ' 秋港镇 ' } },
      preview: { ...redesign.preview, edit: { type: 'rename', target: 'town', name: '秋港镇' }, building: null },
    } as Proposal
    expect(proposalLines(rename)).toEqual([{ text: '小镇改名为「秋港镇」', cost: null }])
    setLocale('en')
    expect(proposalTitle(redesign)).toBe('Redesign')
    expect(proposalErrorText('RENAME_LIMIT', '这个名称今天已修改')).toBe('This name was already changed today, try again next world day')
    setLocale('zh')
    expect(proposalErrorText('RENAME_LIMIT', '这个名称今天已修改')).toBe('这个名称今天已修改')
  })

  it('地图预览只取本岛建造提案里的建筑', () => {
    expect(proposalBuildings([apply, buy, note, redesign], 7)).toEqual([
      { kind: 'shop', x: 4, y: 5, name: '<b>猫咖</b>' },
      { kind: 'tree', x: 1, y: 2, name: null },
    ])
    expect(proposalBuildings([apply], 8)).toEqual([])
    expect(proposalBuildings([apply], null)).toEqual([])
  })

  it('describeAction 与建造计划一致', () => {
    expect(describeAction({ type: 'build', kind: 'home', x: 3, y: 4 })).toBe('住宅 @ (3, 4)')
  })
})

const wonder = (over: { description?: string; model?: string; replacesTitle?: string | null } = {}): Proposal => ({
  ...base,
  id: 5,
  kind: 'wonder',
  payload: {
    kind: 'wonder',
    islandId: 7,
    title: '长城',
    description: over.description ?? '',
    model: over.model ?? '',
    pieces: 6,
    pieceHeight: 64,
    content: 'iVBORw0KGgo=',
    cells: [[1, 2, 0]],
  },
  preview: { cells: 41, pieces: 6, bytes: 900, replacesTitle: over.replacesTitle ?? null },
})

describe('奇观提案', () => {
  it('wonder proposal title and lines', () => {
    const full = wonder({ description: '  <i>绕岛一圈</i>\n第二行 ', model: '<b>某模型</b>', replacesTitle: '灯塔' })
    expect(proposalTitle(full)).toBe('奇观《长城》')
    expect(proposalLines(full)).toEqual([
      { text: '6 种块 · 占 41 格', cost: null },
      { text: '<i>绕岛一圈</i>\n第二行', cost: null },
      { text: '免费', cost: null },
      { text: 'AI 自报：<b>某模型</b>', cost: null },
      { text: '替换《灯塔》', cost: null },
    ])
    expect(proposalLines(wonder()).map((l) => l.text)).toEqual(['6 种块 · 占 41 格', '免费'])
    // 只有空白的简介不占一行
    expect(proposalLines(wonder({ description: ' \n ' }))).toHaveLength(2)
  })

  it('proposalTotal is 0 for a wonder', () => {
    expect(proposalTotal(wonder())).toBe(0)
    expect(proposalBalanceAfter(wonder(), 12)).toBe(12)
  })

  it('proposalErrorText covers the four wonder codes', () => {
    const codes = ['OCCUPIED', 'WONDER_LIMIT', 'WONDERS_CLOSED', 'INVALID_WONDER']
    expect(codes.map((c) => proposalErrorText(c, 'server'))).toEqual([
      '有格子已经被占了，请让 AI 重新提交',
      '这座岛已经有 5 件奇观，先拆掉一件',
      '奇观暂时没有开放',
      '图片不合规，请让 AI 用 validate_wonder 自查后重新提交',
    ])
    setLocale('en', false)
    try {
      expect(codes.map((c) => proposalErrorText(c, 'server'))).toEqual([
        'Some tiles are already taken. Ask the AI to submit again.',
        'This island already has 5 wonders. Remove one first.',
        "Wonders aren't open yet.",
        "The image doesn't meet the rules. Ask the AI to check it with validate_wonder and submit again.",
      ])
      expect(proposalTitle(wonder())).toBe('Wonder "长城"')
      expect(proposalLines(wonder({ model: 'M', replacesTitle: '灯塔' })).map((l) => l.text)).toEqual([
        'Piece types: 6 · Tiles: 41',
        'Free',
        'Model reported by the AI: M',
        'Replaces "灯塔"',
      ])
    } finally {
      setLocale('zh', false)
    }
  })
})

describe('countdown', () => {
  const at = Date.parse('2026-12-19T10:00:00Z')
  it('显示 m:ss，向上取整', () => {
    expect(countdown('2026-12-19T10:05:00Z', at)).toBe('5:00')
    expect(countdown('2026-12-19T10:05:00Z', at + 500)).toBe('5:00')
    expect(countdown('2026-12-19T10:05:00Z', at + 1000)).toBe('4:59')
    expect(countdown('2026-12-19T10:00:09Z', at)).toBe('0:09')
  })
  it('到期或时间无效返回 null', () => {
    expect(countdown('2026-12-19T10:00:00Z', at)).toBeNull()
    expect(countdown('2026-12-19T09:59:00Z', at)).toBeNull()
    expect(countdown('坏', at)).toBeNull()
  })
  it('unexpired 去掉已到期的', () => {
    expect(unexpired([apply, { ...buy, expiresAt: '2026-12-19T09:00:00Z' }], at).map((p) => p.id)).toEqual([1])
  })
})

describe('错误与凭据', () => {
  it('按错误码给出原因，未知码用服务端文字', () => {
    expect(proposalErrorText('STATE_CHANGED', 'x')).toContain('重新提案')
    expect(proposalErrorText('PRICE_CHANGED', 'x')).toContain('价格变了')
    expect(proposalErrorText('PROPOSAL_EXPIRED', 'x')).toContain('已过期')
    expect(proposalErrorText('AGENT_TOKEN_INVALID', 'x')).toContain('凭据')
    expect(proposalErrorText('OVER_MAX_SPEND', '需要花费 40，超过上限 30')).toContain('超过上限 30')
    expect(proposalErrorText('WHATEVER', '服务端说明')).toBe('服务端说明')
  })

  it('凭据范围与状态', () => {
    const g: AgentGrant = {
      id: 1,
      scope: 'propose',
      label: 'x',
      createdAt: '2026-12-19T10:00:00Z',
      expiresAt: '2026-12-20T10:00:00Z',
      revokedAt: null,
      lastUsedAt: null,
      kind: 'manual',
      connectionExpiresAt: null,
    }
    const now = Date.parse('2026-12-19T12:00:00Z')
    expect(scopeName('read')).toBe('只读')
    expect(scopeName('propose')).toBe('读取＋提案')
    expect(grantState(g, now)).toBe('active')
    expect(grantState(g, Date.parse('2026-12-20T10:00:00Z'))).toBe('expired')
    expect(grantState({ ...g, revokedAt: '2026-12-19T11:00:00Z' }, now)).toBe('revoked')
    // 授权连接：访问令牌 24 小时轮换，是否有效看连接到期时间
    const o: AgentGrant = { ...g, kind: 'oauth', connectionExpiresAt: '2027-01-18T10:00:00Z' }
    expect(grantState(o, Date.parse('2026-12-20T10:00:00Z'))).toBe('active')
    expect(grantState(o, Date.parse('2027-01-19T10:00:00Z'))).toBe('expired')
  })

  it('formatTime 转成本地时间', () => {
    const d = new Date(2026, 11, 19, 8, 5)
    expect(formatTime(d.toISOString())).toBe('12-19 08:05')
    expect(formatTime('坏')).toBe('坏')
  })

  it('formatDate 只取本地月日', () => {
    expect(formatDate(new Date(2027, 0, 18, 23, 59).toISOString())).toBe('01-18')
    expect(formatDate(new Date(2026, 11, 9, 0, 0).toISOString())).toBe('12-09')
    expect(formatDate('坏')).toBe('坏')
  })
})

describe('英文', () => {
  it('提案说明、错误、有效期与时间随语言切换', () => {
    setLocale('en', false)
    try {
      expect(proposalTitle(buy)).toBe('Purchase')
      expect(proposalLines(buy)[0].text).toBe('Buy "拿铁" × 1 at 阿福\'s "猫咖"')
      expect(proposalLines(note, { shownIslandId: 9, ownIslandId: 3 })[0].text).toBe('On island #7, history entry #4')
      expect(describeAction({ type: 'set_price', price: 9 })).toBe('Set price to 9 coins')
      expect(proposalErrorText('SOLD_OUT', 'x')).toBe("Sold out. The plan didn't run.")
      expect(proposalErrorText('WHATEVER', 'server text')).toBe('server text')
      expect(scopeName('read')).toBe('Read only')
      expect(TTL_OPTIONS[0].label).toBe('1 hour')
      expect(formatTime(new Date(2026, 11, 19, 8, 5).toISOString())).toBe('Dec 19, 08:05')
      expect(formatDate(new Date(2027, 0, 18, 23, 59).toISOString())).toBe('Jan 18')
    } finally {
      setLocale('zh', false)
    }
    expect(TTL_OPTIONS[0].label).toBe('1 小时')
  })
})
