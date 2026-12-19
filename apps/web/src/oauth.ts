// 远程 MCP 授权页与「连接 AI」面板的纯函数（便于测试，视图只做展示）。
import { t } from './i18n'

/** 授权请求里允许透传的 OAuth 参数。 */
const OAUTH_PARAMS = [
  'response_type',
  'client_id',
  'redirect_uri',
  'code_challenge',
  'code_challenge_method',
  'state',
  'scope',
  'resource',
]

/** 只保留 OAuth 参数（按原顺序、原值），丢掉其他。 */
export function authorizeQuery(search: string): string {
  const src = new URLSearchParams(search)
  const out = new URLSearchParams()
  for (const [k, v] of src) if (OAUTH_PARAMS.includes(k)) out.append(k, v)
  return out.toString()
}

/** 同上，但给 POST 的 JSON 用：每个参数取第一个值。 */
export function authorizeParams(search: string): Record<string, string> {
  const out: Record<string, string> = {}
  for (const [k, v] of new URLSearchParams(authorizeQuery(search))) if (!(k in out)) out[k] = v
  return out
}

/** GitHub 登录后回到本授权页：整个地址编码后放进 return_to。 */
export function githubReturnTo(pathname: string, search: string): string {
  return `/auth/github/start?intent=login&return_to=${encodeURIComponent(pathname + search)}`
}

/** 远程 MCP 地址。 */
export function mcpUrl(origin: string): string {
  return `${origin}/mcp`
}

/** Claude Code 添加远程服务器的命令。 */
export function mcpCommand(origin: string): string {
  return `claude mcp add --transport http town ${mcpUrl(origin)}`
}

export type GrantKind = 'manual' | 'oauth'

export function grantKindLabel(kind: GrantKind): string {
  return kind === 'oauth' ? t('agent.kindOauth') : t('agent.kindManual')
}
