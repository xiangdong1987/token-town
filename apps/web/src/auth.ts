// GitHub 登录、绑定与一次性登录链接的网页侧辅助函数（纯函数，便于测试）。

/** 服务端回调跳转时带回的 `auth=<结果码>` → 中文提示。 */
const AUTH_MESSAGES: Record<string, string> = {
  github_login_ok: '已用 GitHub 登录',
  github_not_bound: '这个 GitHub 还没有绑定任何岛。请先用邀请链接入驻，再到岛上的「账号」里绑定 GitHub。',
  github_bind_ok: '已绑定 GitHub，以后换浏览器也能用它登录',
  github_join_ok: '入驻成功，已绑定 GitHub',
  GITHUB_ALREADY_BOUND: '这个 GitHub 已经绑定了别的岛，没有做任何改动',
  PLAYER_ALREADY_BOUND: '你已经绑定过一个 GitHub，没有做任何改动',
  AUTH_STATE_INVALID: '这次登录请求已失效，请重新点一次',
  GITHUB_FAILED: '没能从 GitHub 拿到授权，请重试',
  UNAUTHORIZED: '请先登录，再绑定 GitHub',
  INVITE_INVALID: '邀请码无效、已使用或已过期',
  INVALID_TEXT: '昵称需为 1–16 个字符',
  LOGIN_LINK_INVALID: '登录链接无效、已用过或已过期',
}

/** 全部已知结果码（测试用）。 */
export const AUTH_CODES = Object.keys(AUTH_MESSAGES)

const AUTH_OK = new Set(['github_login_ok', 'github_bind_ok', 'github_join_ok'])

/** 结果码 → 中文提示；未知码给通用提示。 */
export function authMessage(code: string): string {
  return Object.hasOwn(AUTH_MESSAGES, code) ? AUTH_MESSAGES[code] : '登录没有完成，请重试'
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

export type GithubIntent = 'login' | 'bind' | 'join'

/** 发起 GitHub 授权的站内地址（整页跳转，不是 fetch）。 */
export function githubStartUrl(intent: GithubIntent, join?: { code: string; nickname: string }): string {
  const q = new URLSearchParams({ intent })
  if (intent === 'join' && join) {
    q.set('code', join.code)
    q.set('nickname', join.nickname.trim())
  }
  return `/auth/github/start?${q}`
}
