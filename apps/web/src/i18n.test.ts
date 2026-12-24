import { afterEach, describe, expect, it } from 'vitest'
import { detectLocale, format, setLocale, t } from './i18n'
import { errorMessage } from './errors'
import { messages } from './locales'

afterEach(() => setLocale('zh', false))

describe('i18n', () => {
  it('首次访问按浏览器语言选择，已保存的选择优先', () => {
    expect(detectLocale(null, ['zh-CN', 'en'])).toBe('zh')
    expect(detectLocale(null, ['en-US', 'zh-TW'])).toBe('zh')
    expect(detectLocale(null, ['en-US'])).toBe('en')
    expect(detectLocale(null, [])).toBe('zh')
    expect(detectLocale('en', ['zh-CN'])).toBe('en')
  })

  it('替换占位符，未提供的保持原样', () => {
    expect(format('需要 {n}，现有 {m}', { n: 3 })).toBe('需要 3，现有 {m}')
  })

  it('t 随当前语言切换', () => {
    expect(t('common.loading')).toBe('加载中…')
    setLocale('en', false)
    expect(t('common.loading')).toBe('Loading…')
  })

  it('中英文词条的键完全一致', () => {
    expect(Object.keys(messages.en).sort()).toEqual(Object.keys(messages.zh).sort())
  })

  it('错误文案：中文用服务端原文，英文按错误码翻译，未知码退回原文', () => {
    expect(errorMessage('INSUFFICIENT_FUNDS', '余额不足：需要 30，现有 5', 422)).toBe('余额不足：需要 30，现有 5')
    setLocale('en', false)
    expect(errorMessage('INSUFFICIENT_FUNDS', '余额不足：需要 30，现有 5', 422)).toBe('Not enough coins')
    expect(errorMessage('SOMETHING_NEW', '新错误', 400)).toBe('新错误')
    expect(errorMessage('NETWORK', null, 502)).toBe('Request failed (502)')
  })

  it('奇观的错误码有中英文文案', () => {
    const codes = ['WONDER_NOT_FOUND', 'WONDERS_CLOSED', 'WONDER_LIMIT', 'INVALID_WONDER']
    // 服务端没给 message 时中文走词条
    expect(codes.map((c) => errorMessage(c, null, 422))).toEqual([
      '没有这件奇观，可能已经被拆除', '奇观暂时没有开放', '这座岛已经有 5 件奇观，先拆掉一件', '奇观的图片或格子不合规',
    ])
    setLocale('en', false)
    expect(codes.map((c) => errorMessage(c, '服务端中文', 422))).toEqual([
      'This wonder no longer exists', 'Wonders are not open right now',
      'This island already has 5 wonders, remove one first', "The wonder's image or cells are not valid",
    ])
  })
})
