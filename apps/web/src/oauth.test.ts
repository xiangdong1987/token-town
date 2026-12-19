import { describe, expect, it } from 'vitest'
import { setLocale } from './i18n'
import { authorizeQuery, githubReturnTo, grantKindLabel, mcpCommand } from './oauth'

describe('oauth', () => {
  it('authorizeQuery keeps only OAuth params', () => {
    expect(authorizeQuery('?client_id=a&redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcb&state=s%26x&evil=1')).toBe(
      'client_id=a&redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcb&state=s%26x',
    )
  })
  it('githubReturnTo encodes the whole authorize url', () => {
    expect(githubReturnTo('/oauth/authorize', '?client_id=a&state=b')).toBe(
      '/auth/github/start?intent=login&return_to=%2Foauth%2Fauthorize%3Fclient_id%3Da%26state%3Db',
    )
  })
  it('mcpCommand uses the site origin', () => {
    expect(mcpCommand('https://town.xfuteam.com')).toBe('claude mcp add --transport http town https://town.xfuteam.com/mcp')
  })
  it('grantKindLabel', () => {
    expect(grantKindLabel('oauth')).toBe('授权连接')
    expect(grantKindLabel('manual')).toBe('手动凭据')
    setLocale('en', false)
    try {
      expect(grantKindLabel('oauth')).toBe('Authorized connection')
      expect(grantKindLabel('manual')).toBe('Manual credential')
    } finally {
      setLocale('zh', false)
    }
  })
})
