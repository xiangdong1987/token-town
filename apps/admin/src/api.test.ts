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
  reasonLabel,
  signed,
  wonderPreviewUrl,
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

  it('能下架和能恢复的状态：自动隐藏未复核的两样都行，已拆除的都不行', () => {
    const can = (state: 'live' | 'hidden' | 'removed', reviewed: boolean) => {
      const wonder = { state, reviewed }
      return [canTakedown(wonder), canRestore(wonder)]
    }
    expect(can('live', false)).toEqual([true, false])
    expect(can('live', true)).toEqual([true, false])
    expect(can('hidden', false)).toEqual([true, true])
    expect(can('hidden', true)).toEqual([false, true])
    expect(can('removed', false)).toEqual([false, false])
    expect(can('removed', true)).toEqual([false, false])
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
