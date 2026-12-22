import { describe, expect, it } from 'vitest'
import { setLocale } from './i18n'
import { AUTH_CODES, authMessage, authNotice, githubStartUrl, redeemFromAddress, stripParam, takeParam } from './auth'

// 服务端 auth_github.rs / accounts.rs 会带回网页的全部结果码
const SERVER_CODES = [
  'github_login_ok',
  'github_not_bound',
  'github_bind_ok',
  'github_join_ok',
  'GITHUB_ALREADY_BOUND',
  'PLAYER_ALREADY_BOUND',
  'AUTH_STATE_INVALID',
  'GITHUB_FAILED',
  'UNAUTHORIZED',
  'INVITE_INVALID',
  'INVALID_TEXT',
  'LOGIN_LINK_INVALID',
  'GITHUB_TOO_NEW',
  'SIGNUP_FULL',
  'SIGNUP_CLOSED',
]
const FALLBACK = authMessage('SOMETHING_NEW')

function fakeHistory() {
  const calls: string[] = []
  return { calls, state: null, replaceState: (_s: unknown, _t: string, url?: string | URL | null) => void calls.push(String(url)) }
}

describe('authMessage', () => {
  it('每个结果码都有专门的中文提示', () => {
    expect(new Set(AUTH_CODES)).toEqual(new Set(SERVER_CODES))
    for (const code of SERVER_CODES) {
      const text = authMessage(code)
      expect(text, code).not.toBe(FALLBACK)
      expect(text, code).toMatch(/[\u4e00-\u9fff]/)
      expect(text, code).not.toContain(code)
    }
  })

  it('未知码给通用提示', () => {
    expect(FALLBACK).toBe('登录没有完成，请重试')
    expect(authMessage('')).toBe(FALLBACK)
    expect(authMessage('constructor')).toBe(FALLBACK)
    expect(authMessage('toString')).toBe(FALLBACK)
  })

  it('只有三个成功码算成功', () => {
    const ok = SERVER_CODES.filter((c) => authNotice(c).ok)
    expect(ok.sort()).toEqual(['github_bind_ok', 'github_join_ok', 'github_login_ok'])
    expect(authNotice('github_not_bound').ok).toBe(false)
    expect(authNotice('???').ok).toBe(false)
  })
})

describe('authMessage 英文', () => {
  it('每个结果码都有英文提示，切回中文恢复', () => {
    setLocale('en', false)
    try {
      for (const code of SERVER_CODES) expect(authMessage(code), code).not.toMatch(/[\u4e00-\u9fff]/)
      expect(authMessage('github_login_ok')).toBe('Signed in with GitHub')
      expect(authMessage('???')).toBe("Sign-in didn't finish. Please try again.")
    } finally {
      setLocale('zh', false)
    }
    expect(authMessage('github_login_ok')).toBe('已用 GitHub 登录')
  })
})

describe('stripParam / takeParam', () => {
  it('去掉 auth，保留其余参数与锚点', () => {
    expect(stripParam('https://t.example/join?code=ab12&auth=INVITE_INVALID#x', 'auth')).toEqual({
      value: 'INVITE_INVALID',
      cleaned: '/join?code=ab12#x',
    })
    expect(stripParam('https://t.example/island/3?auth=github_login_ok', 'auth')).toEqual({
      value: 'github_login_ok',
      cleaned: '/island/3',
    })
  })

  it('没有该参数时不改地址栏', () => {
    const h = fakeHistory()
    expect(takeParam('auth', { href: 'https://t.example/island/3' }, h)).toBeNull()
    expect(h.calls).toEqual([])
  })

  it('读到后立即 replaceState 抹掉', () => {
    const h = fakeHistory()
    expect(takeParam('auth', { href: 'https://t.example/?auth=GITHUB_FAILED' }, h)).toBe('GITHUB_FAILED')
    expect(h.calls).toEqual(['/'])
  })
})

describe('redeemFromAddress', () => {
  const token = 'a'.repeat(64)

  it('先抹掉地址栏里的令牌，再兑换', async () => {
    const h = fakeHistory()
    const seen: { token: string; history: string[] }[] = []
    const p = redeemFromAddress(
      async (t) => {
        seen.push({ token: t, history: [...h.calls] })
        return 'ok'
      },
      { href: `https://t.example/login?token=${token}` },
      h,
    )
    expect(h.calls).toEqual(['/login'])
    expect(h.calls.join()).not.toContain(token)
    await expect(p).resolves.toBe('ok')
    expect(seen).toEqual([{ token, history: ['/login'] }])
  })

  it('没有令牌时不发请求', () => {
    const h = fakeHistory()
    let called = false
    const p = redeemFromAddress(
      async () => {
        called = true
      },
      { href: 'https://t.example/login' },
      h,
    )
    expect(p).toBeNull()
    expect(called).toBe(false)
  })

  it('空令牌也抹掉、不发请求', () => {
    const h = fakeHistory()
    expect(redeemFromAddress(async () => 1, { href: 'https://t.example/login?token=' }, h)).toBeNull()
    expect(h.calls).toEqual(['/login'])
  })
})

describe('githubStartUrl', () => {
  it('登录与绑定只带意图', () => {
    expect(githubStartUrl('login')).toBe('/auth/github/start?intent=login')
    expect(githubStartUrl('bind')).toBe('/auth/github/start?intent=bind')
  })

  it('入驻带上邀请码与昵称（编码、去首尾空白）', () => {
    const url = githubStartUrl('join', { code: 'ab12', nickname: ' 小 岛&主 ' })
    const q = new URL(url, 'https://t.example').searchParams
    expect(url.startsWith('/auth/github/start?')).toBe(true)
    expect(q.get('intent')).toBe('join')
    expect(q.get('code')).toBe('ab12')
    expect(q.get('nickname')).toBe('小 岛&主')
  })

  it('开放注册只带昵称', () => {
    const url = githubStartUrl('signup', { nickname: ' 阿木 ' })
    const q = new URL(url, 'https://t.example').searchParams
    expect(q.get('intent')).toBe('signup')
    expect(q.get('nickname')).toBe('阿木')
    expect(q.has('code')).toBe(false)
  })
})
