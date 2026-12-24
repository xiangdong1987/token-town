import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  ApiError,
  actionAmount,
  actionLabel,
  adjustError,
  api,
  authNotice,
  canRestore,
  canTakedown,
  previewError,
  reasonLabel,
  signed,
  wonderPreviewUrl,
  wonderStateLabel,
} from './api'

describe('adjustError', () => {
  it('接受补发与不会让余额为负的扣回', () => {
    expect(adjustError('25', '补偿', 100)).toBeNull()
    expect(adjustError('-100', '扣回', 100)).toBeNull()
    expect(adjustError(' +3 ', '补偿', 0)).toBeNull()
  })

  it('拒绝负余额、零、非整数、超限与空原因', () => {
    expect(adjustError('-101', '扣回', 100)).toContain('负数')
    expect(adjustError('0', 'x', 100)).toContain('非零')
    expect(adjustError('1.5', 'x', 100)).toContain('整数')
    expect(adjustError('100001', 'x', 100)).toContain('100000')
    expect(adjustError('5', '   ', 100)).toContain('原因')
  })
})

describe('labels', () => {
  it('账本原因与处置类型有中文名，未知的原样显示', () => {
    expect(reasonLabel('admin_adjust')).toBe('运营调整')
    expect(reasonLabel('mystery')).toBe('mystery')
    expect(actionLabel('freeze')).toBe('冻结')
    expect(signed(5)).toBe('+5')
    expect(signed(-5)).toBe('-5')
    expect(signed(0)).toBe('0')
  })

  it('发奖有中文名，调整单与发奖显示金额', () => {
    expect(reasonLabel('pr_award')).toBe('贡献奖励')
    expect(actionLabel('award')).toBe('贡献奖励')
    expect(actionAmount({ action: 'award', payload: { amount: 50 } })).toBe('+50')
    expect(actionAmount({ action: 'adjust', payload: { amount: -3 } })).toBe('-3')
    expect(actionAmount({ action: 'freeze', payload: {} })).toBe('')
  })
})

describe('request', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('处置带幂等键与 JSON，只走 /admin/v1', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response('{"id":1}', { status: 200 }))
    vi.stubGlobal('fetch', fetchMock)
    await api.act({ type: 'freeze', playerId: 7, reason: '刷币' }, 'k-1')
    const [url, init] = fetchMock.mock.calls[0]
    expect(url).toBe('/admin/v1/actions')
    expect(init.method).toBe('POST')
    expect(init.headers['Idempotency-Key']).toBe('k-1')
    expect(init.headers['Content-Type']).toBe('application/json')
    expect(init.headers.Authorization).toBeUndefined()
    expect(JSON.parse(init.body)).toEqual({ type: 'freeze', playerId: 7, reason: '刷币' })
  })

  it('错误转成 ApiError', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        new Response('{"code":"ADMIN_UNAUTHORIZED","message":"请先登录运营后台"}', { status: 401 }),
      ),
    )
    const err = await api.me().catch((e) => e)
    expect(err).toBeInstanceOf(ApiError)
    expect(err.status).toBe(401)
    expect(err.code).toBe('ADMIN_UNAUTHORIZED')
  })
})

describe('wonders', () => {
  afterEach(() => vi.unstubAllGlobals())

  function stubFetch(body: string) {
    const fetchMock = vi.fn().mockImplementation(async () => new Response(body, { status: 200 }))
    vi.stubGlobal('fetch', fetchMock)
    return fetchMock
  }

  it('列表带筛选与翻页游标', async () => {
    const fetchMock = stubFetch('{"wonders":[],"nextBefore":null}')
    await api.wonders('reported', 42)
    expect(fetchMock.mock.calls[0][0]).toBe('/admin/v1/wonders?filter=reported&before=42')
    expect(fetchMock.mock.calls[0][1].method).toBe('GET')
    await api.wonders('all')
    expect(fetchMock.mock.calls[1][0]).toBe('/admin/v1/wonders?filter=all')
  })

  it('下架带幂等键与奇观编号', async () => {
    const fetchMock = stubFetch('{"id":1}')
    await api.act({ type: 'takedown', wonderId: 7, reason: 'x' }, 'k-2')
    const [url, init] = fetchMock.mock.calls[0]
    expect(url).toBe('/admin/v1/actions')
    expect(init.method).toBe('POST')
    expect(init.headers['Idempotency-Key']).toBe('k-2')
    expect(JSON.parse(init.body)).toEqual({ type: 'takedown', wonderId: 7, reason: 'x' })
  })

  it('效果图地址与动作名', () => {
    expect(wonderPreviewUrl(7)).toBe('/admin/v1/wonders/7/preview.png')
    expect(actionLabel('takedown')).toBe('撤下作品')
    expect(actionLabel('restore')).toBe('恢复作品')
  })

  it('能下架和能恢复看有没有下架原因：自动隐藏未复核的两样都行，已拆除的同样处理', () => {
    const can = (hiddenReason: string | null, reviewed: boolean) => {
      const wonder = { hiddenReason, reviewed }
      return [canTakedown(wonder), canRestore(wonder)]
    }
    // 展出中、或拆掉时没下架的。
    expect(can(null, false)).toEqual([true, false])
    expect(can(null, true)).toEqual([true, false])
    // 下架的（不管拆没拆）。
    expect(can('多人举报，等待运营处理', false)).toEqual([true, true])
    expect(can('不合适', true)).toEqual([false, true])
  })

  it('已拆除又下架过的，两件事都显示出来', () => {
    const label = (state: 'live' | 'hidden' | 'removed', hiddenReason: string | null, reviewed: boolean) =>
      wonderStateLabel({ state, hiddenReason, reviewed })
    expect(label('live', null, false)).toBe('展出中')
    expect(label('hidden', 'x', true)).toBe('已下架')
    expect(label('hidden', 'x', false)).toBe('自动隐藏，待处理')
    expect(label('removed', null, false)).toBe('已拆除')
    expect(label('removed', 'x', true)).toBe('已拆除 · 已下架')
    expect(label('removed', 'x', false)).toBe('已拆除 · 自动隐藏，待处理')
  })

  it('效果图加载失败：只有按记录图片应已删除时才说已删除', () => {
    const now = Date.parse('2026-12-24T00:00:00Z')
    const error = (state: 'live' | 'hidden' | 'removed', purgeAfter: string | null) =>
      previewError({ state, purgeAfter }, now)
    expect(error('removed', null)).toBe('图片已删除')
    expect(error('removed', '2026-12-23T00:00:00Z')).toBe('图片已删除')
    expect(error('removed', '2026-12-30T00:00:00Z')).toBe('加载失败')
    expect(error('live', null)).toBe('加载失败')
    expect(error('hidden', null)).toBe('加载失败')
  })
})

describe('authNotice', () => {
  it('把 GitHub 回调的结果码换成提示', () => {
    expect(authNotice('ADMIN_GITHUB_NOT_LINKED')).toBe('这个 GitHub 账号没有绑定运营账号')
    expect(authNotice('AUTH_STATE_INVALID')).toBe('GitHub 登录已过期，请重新点一次')
    expect(authNotice('GITHUB_FAILED')).toBe('GitHub 授权没有完成')
    expect(authNotice('github_totp')).toBeNull()
    expect(authNotice('whatever')).toBeNull()
    expect(authNotice(null)).toBeNull()
  })
})
