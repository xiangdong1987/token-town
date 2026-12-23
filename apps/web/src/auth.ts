// GitHub 登录、绑定与一次性登录链接的网页侧辅助函数（纯函数，便于测试）。
import { t } from './i18n'
import type { MessageKey } from './locales'

/** 服务端回调跳转时带回的 `auth=<结果码>`；提示文字在 locales/auth.ts，键与结果码同名。 */
const AUTH_MESSAGE_KEYS = {
  github_login_ok: 'auth.github_login_ok',
  github_not_bound: 'auth.github_not_bound',
  github_bind_ok: 'auth.github_bind_ok',
  github_join_ok: 'auth.github_join_ok',
  GITHUB_ALREADY_BOUND: 'auth.GITHUB_ALREADY_BOUND',
  PLAYER_ALREADY_BOUND: 'auth.PLAYER_ALREADY_BOUND',
  AUTH_STATE_INVALID: 'auth.AUTH_STATE_INVALID',
  GITHUB_FAILED: 'auth.GITHUB_FAILED',
  UNAUTHORIZED: 'auth.UNAUTHORIZED',
  INVITE_INVALID: 'auth.INVITE_INVALID',
  INVALID_TEXT: 'auth.INVALID_TEXT',
  LOGIN_LINK_INVALID: 'auth.LOGIN_LINK_INVALID',
  GITHUB_TOO_NEW: 'auth.GITHUB_TOO_NEW',
  SIGNUP_FULL: 'auth.SIGNUP_FULL',
  SIGNUP_CLOSED: 'auth.SIGNUP_CLOSED',
} satisfies Record<string, MessageKey>

/** 全部已知结果码（测试用）。 */
export const AUTH_CODES = Object.keys(AUTH_MESSAGE_KEYS)

const AUTH_OK = new Set(['github_login_ok', 'github_bind_ok', 'github_join_ok'])

/** 结果码 → 当前语言的提示；未知码给通用提示。 */
export function authMessage(code: string): string {
  return Object.hasOwn(AUTH_MESSAGE_KEYS, code)
    ? t(AUTH_MESSAGE_KEYS[code as keyof typeof AUTH_MESSAGE_KEYS])
    : t('auth.fallback')
}

/** 网页上一条登录结果提示。 */
export interface AuthNotice {
  text: string
  ok: boolean
}

export function authNotice(code: string): AuthNotice {
  return { text: authMessage(code), ok: AUTH_OK.has(code) }
}

/** 去掉地址里的某个查询参数，返回（参数值, 去掉后的站内地址）。 */
export function stripParam(href: string, name: string): { value: string | null; cleaned: string } {
  const url = new URL(href)
  const value = url.searchParams.get(name)
  url.searchParams.delete(name)
  return { value, cleaned: `${url.pathname}${url.search}${url.hash}` }
}

type Loc = Pick<Location, 'href'>
type Hist = Pick<History, 'replaceState' | 'state'>

/** 读出地址栏里的某个参数并立即用 replaceState 抹掉（不新增历史记录）。没有该参数时不动地址栏。 */
export function takeParam(name: string, loc: Loc = location, hist: Hist = history): string | null {
  const { value, cleaned } = stripParam(loc.href, name)
  if (value !== null) hist.replaceState(hist.state, '', cleaned)
  return value
}

/**
 * `/login?token=…`：先抹掉地址栏里的令牌，再兑换。没有令牌时不发请求，返回 null。
 * redeem 可替换，便于测试。
 */
export function redeemFromAddress<T>(
  redeem: (token: string) => Promise<T>,
  loc: Loc = location,
  hist: Hist = history,
): Promise<T> | null {
  const token = takeParam('token', loc, hist)
  return token ? redeem(token) : null
}

export type GithubIntent = 'login' | 'bind' | 'join' | 'signup'

/** 发起 GitHub 授权的站内地址（整页跳转，不是 fetch）。 */
export function githubStartUrl(intent: GithubIntent, join?: { code?: string; nickname: string }): string {
  const q = new URLSearchParams({ intent })
  if ((intent === 'join' || intent === 'signup') && join) {
    if (intent === 'join') q.set('code', join.code ?? '')
    q.set('nickname', join.nickname.trim())
  }
  return `/auth/github/start?${q}`
}
