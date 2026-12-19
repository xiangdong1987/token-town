import { describe, expect, it } from 'vitest'
import type { Building, Proposal } from './api'
import {
  ARTIFACT_MAX_BYTES,
  ArtifactFeed,
  artifactSigns,
  contentBytes,
  exhibitSite,
  formatBytes,
  inspectPng,
  parseArtifactState,
  parseInline,
  parseMarkdown,
  pngDataUrl,
  signAnchor,
  signLabel,
  utf8Bytes,
} from './artifacts'
import { artifactDrafts, proposalLines, proposalTitle, proposalTotal } from './proposals'

/** 拼一张最小的 PNG（签名 + IHDR + IEND），CRC 不校验。 */
function png(width: number, height: number, opts: { sig?: number[]; tail?: string; pad?: number } = {}): string {
  const u32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]
  const ascii = (s: string) => [...s].map((c) => c.charCodeAt(0))
  const bytes = [
    ...(opts.sig ?? [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    ...u32(13), ...ascii('IHDR'), ...u32(width), ...u32(height), 8, 6, 0, 0, 0, 0, 0, 0, 0,
    ...new Array(opts.pad ?? 0).fill(0),
    ...u32(0), ...ascii(opts.tail ?? 'IEND'), 0xae, 0x42, 0x60, 0x82,
  ]
  let bin = ''
  for (const b of bytes) bin += String.fromCharCode(b)
  return btoa(bin)
}

const studio = (x: number, y: number): Building => ({ kind: 'studio', x, y, name: null })
const home = (x: number, y: number): Building => ({ kind: 'home', x, y, name: null })

describe('parseArtifactState', () => {
  it('接受空展位与合法作品', () => {
    expect(parseArtifactState({ revision: 0, artifact: null })).toEqual({ revision: 0, artifact: null })
    const a = { title: '潮汐钓场', description: '', format: 'html', content: '<p>hi</p>', x: 3, y: 4 }
    expect(parseArtifactState({ revision: 2, artifact: a })).toEqual({ revision: 2, artifact: a })
  })

  it('形状不对一律拒绝', () => {
    expect(() => parseArtifactState(null)).toThrow()
    expect(() => parseArtifactState({ revision: -1, artifact: null })).toThrow()
    expect(() => parseArtifactState({ revision: 1.5, artifact: null })).toThrow()
    expect(() => parseArtifactState({ revision: 1 })).toThrow()
    const base = { title: 't', description: '', content: 'x', x: 1, y: 1 }
    expect(() => parseArtifactState({ revision: 1, artifact: { ...base, format: 'svg' } })).toThrow()
    expect(() => parseArtifactState({ revision: 1, artifact: { ...base, format: 'png', x: '1' } })).toThrow()
    expect(() => parseArtifactState({ revision: 1, artifact: { ...base, format: 'png', content: 5 } })).toThrow()
  })

  it('只保留契约字段', () => {
    const s = parseArtifactState({
      revision: 1,
      artifact: { title: 't', description: 'd', format: 'markdown', content: '#', x: 1, y: 2, author: '模型说的作者', price: 99 },
    })
    expect(s.artifact).toEqual({ title: 't', description: 'd', format: 'markdown', content: '#', x: 1, y: 2 })
  })
})

describe('展位', () => {
  it('按 y、x 升序取第一栋工作室；桌子不算', () => {
    expect(exhibitSite([home(0, 0), { kind: 'desk', x: 0, y: 1, name: null }])).toBeNull()
    expect(exhibitSite([studio(5, 3), studio(2, 4), studio(1, 3)])).toEqual({ x: 1, y: 3 })
  })

  it('服务端坐标上有工作室就挂那里，否则由当前第一栋承接', () => {
    const bs = [studio(5, 3), studio(1, 9)]
    expect(signAnchor(bs, 1, 9)).toEqual({ x: 1, y: 9 })
    expect(signAnchor(bs, 7, 7)).toEqual({ x: 5, y: 3 })
    expect(signAnchor([home(1, 9)], 1, 9)).toBeNull()
  })

  it('回放不显示牌子；草稿与公开版各一块', () => {
    const artifact = { title: '一个很长很长的作品标题啊', description: '', format: 'png' as const, content: '', x: 2, y: 2 }
    const drafts = [{ x: 2, y: 2, format: 'markdown' as const, title: '新手记' }, { x: 2, y: 2, format: 'html' as const, title: '旧的' }]
    expect(artifactSigns({ buildings: [studio(2, 2)], artifact, drafts, replaying: true })).toEqual([])
    expect(artifactSigns({ buildings: [studio(2, 2)], artifact, drafts, replaying: false })).toEqual([
      { x: 2, y: 2, format: 'png', label: '一个很长很长的…', draft: false },
      { x: 2, y: 2, format: 'markdown', label: '新手记', draft: true },
    ])
    // 最后一栋工作室拆掉：没有牌子
    expect(artifactSigns({ buildings: [home(2, 2)], artifact, drafts: [], replaying: false })).toEqual([])
  })

  it('短标题最多 8 个字（按码点）', () => {
    expect(signLabel('  潮汐钓场  ')).toBe('潮汐钓场')
    expect(signLabel('12345678')).toBe('12345678')
    expect(signLabel('123456789')).toBe('1234567…')
    expect(signLabel('🐟🐟🐟🐟🐟🐟🐟🐟🐟')).toBe('🐟🐟🐟🐟🐟🐟🐟…')
  })
})

describe('大小', () => {
  it('UTF-8 字节与格式化', () => {
    expect(utf8Bytes('ab')).toBe(2)
    expect(utf8Bytes('钓')).toBe(3)
    expect(formatBytes(1023)).toBe('1023 B')
    expect(formatBytes(1536)).toBe('1.5 KiB')
  })

  it('PNG 按解码后字节计', () => {
    const b64 = png(1, 1)
    expect(contentBytes({ format: 'png', content: b64 })).toBe(atob(b64).length)
    expect(contentBytes({ format: 'markdown', content: '钓' })).toBe(3)
  })
})

describe('inspectPng', () => {
  it('合法 PNG 给出尺寸', () => {
    expect(inspectPng(png(32, 16))).toEqual({ width: 32, height: 16, bytes: atob(png(32, 16)).length })
    expect(inspectPng(png(512, 512))).not.toBeNull()
    expect(pngDataUrl(png(8, 8))).toMatch(/^data:image\/png;base64,[A-Za-z0-9+/=]+$/)
  })

  it('拒绝伪装格式、超尺寸、超字节和非纯 base64', () => {
    expect(inspectPng(png(513, 1))).toBeNull()
    expect(inspectPng(png(1, 0))).toBeNull()
    expect(inspectPng(png(8, 8, { sig: [0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0, 0] }))).toBeNull()
    expect(inspectPng(png(8, 8, { tail: 'IDAT' }))).toBeNull()
    expect(inspectPng(btoa('<svg onload=alert(1)>'))).toBeNull()
    expect(inspectPng('data:image/png;base64,' + png(8, 8))).toBeNull()
    expect(inspectPng(png(8, 8) + '"')).toBeNull()
    expect(inspectPng('')).toBeNull()
    expect(inspectPng(png(8, 8, { pad: ARTIFACT_MAX_BYTES }))).toBeNull()
    expect(pngDataUrl('AAAA')).toBeNull()
  })
})

describe('安全 Markdown', () => {
  it('行内：粗体、斜体、代码；链接只留文字，图片不加载', () => {
    expect(parseInline('a **b** *c* `d` [e](https://x.test) ![f](https://x.test/i.png) g')).toEqual([
      { t: 'text', text: 'a ' },
      { t: 'strong', text: 'b' },
      { t: 'text', text: ' ' },
      { t: 'em', text: 'c' },
      { t: 'text', text: ' ' },
      { t: 'code', text: 'd' },
      { t: 'text', text: ' e ' },
      { t: 'image', text: 'f' },
      { t: 'text', text: ' g' },
    ])
  })

  it('原始 HTML 与脚本原样当文字', () => {
    const blocks = parseMarkdown('<script>alert(1)</script>\n<img src=x onerror=alert(1)>')
    expect(blocks).toEqual([{ t: 'p', inl: [{ t: 'text', text: '<script>alert(1)</script>\n<img src=x onerror=alert(1)>' }] }])
    // 结果里只有已知节点类型，没有任何 URL
    expect(JSON.stringify(parseMarkdown('[x](javascript:alert(1))'))).not.toContain('javascript')
  })

  it('标题、列表、引用、代码块、分隔线', () => {
    const md = '# 潮汐钓场\n\n开发手记\n第二行\n\n- 鱼\n- 竿\n\n1. 抛\n2. 收\n\n> 引用\n\n```\n<b>x</b>\n```\n\n---\n#### 小标题'
    expect(parseMarkdown(md)).toEqual([
      { t: 'h', level: 1, inl: [{ t: 'text', text: '潮汐钓场' }] },
      { t: 'p', inl: [{ t: 'text', text: '开发手记\n第二行' }] },
      { t: 'ul', items: [[{ t: 'text', text: '鱼' }], [{ t: 'text', text: '竿' }]] },
      { t: 'ol', items: [[{ t: 'text', text: '抛' }], [{ t: 'text', text: '收' }]] },
      { t: 'quote', inl: [{ t: 'text', text: '引用' }] },
      { t: 'code', text: '<b>x</b>' },
      { t: 'hr' },
      { t: 'h', level: 3, inl: [{ t: 'text', text: '小标题' }] },
    ])
  })

  it('未闭合的代码块吃到结尾；snake_case 不当斜体', () => {
    expect(parseMarkdown('```\na\nb')).toEqual([{ t: 'code', text: 'a\nb' }])
    expect(parseInline('tide_fish_game')).toEqual([{ t: 'text', text: 'tide_fish_game' }])
  })
})

describe('ArtifactFeed', () => {
  const s = (revision: number) => ({ revision, artifact: null })

  it('只采用最新一次读取', () => {
    const f = new ArtifactFeed()
    const a = f.begin()
    const b = f.begin()
    expect(f.accept(a, 1, 1, s(1))).toBe(false)
    expect(f.isCurrent(a)).toBe(false)
    expect(f.accept(b, 1, 1, s(1))).toBe(true)
  })

  it('切岛后丢弃旧岛的结果', () => {
    const f = new ArtifactFeed()
    const g = f.begin()
    expect(f.accept(g, 1, 2, s(3))).toBe(false)
    const h = f.begin()
    f.cancel()
    expect(f.accept(h, 2, 2, s(3))).toBe(false)
  })

  it('撤展后迟到的旧版本不能让作品复活', () => {
    const f = new ArtifactFeed()
    const g = f.begin()
    expect(f.offer(1, 1, s(5))).toBe(true)
    expect(f.accept(g, 1, 1, s(4))).toBe(false)
    const h = f.begin()
    expect(f.accept(h, 1, 1, s(5))).toBe(true)
    expect(f.accept(f.begin(), 1, 1, s(6))).toBe(true)
  })
})

describe('作品提案', () => {
  const base = {
    id: 9,
    status: 'pending' as const,
    islandId: 7,
    digest: 'ab',
    result: null,
    grant: { id: 2, label: 'Claude' },
    createdAt: '2026-12-19T10:00:00Z',
    expiresAt: '2026-12-19T10:05:00Z',
    decidedAt: null,
  }
  const draft = (id: number, createdAt: string, previousTitle: string | null, islandId = 7): Proposal => ({
    ...base,
    id,
    createdAt,
    islandId,
    kind: 'artifact',
    payload: {
      kind: 'artifact',
      islandId,
      expectedVersion: 3,
      expectedRevision: 1,
      title: '<b>潮汐钓场</b>',
      description: '',
      format: 'html',
      content: '<script>secret()</script>',
    },
    preview: { x: 4, y: 5, bytes: 2048, previousTitle },
  })

  it('标题、零费用、逐项说明不含正文', () => {
    const p = draft(1, base.createdAt, '旧画')
    expect(proposalTitle(p)).toBe('发布作品')
    expect(proposalTotal(p)).toBe(0)
    const lines = proposalLines(p).map((l) => l.text)
    expect(lines).toEqual(['「<b>潮汐钓场</b>」· 小应用 · 2.0 KiB', '展位：工作室 (4, 5)', '将替换现展「旧画」，确认前旧作品照常展出'])
    expect(lines.join('')).not.toContain('secret')
    expect(proposalLines(draft(1, base.createdAt, null)).map((l) => l.text)[2]).toBe('展位目前空着')
  })

  it('按岛筛出草稿，最新的在前', () => {
    const items = [draft(1, '2026-12-19T10:00:00Z', null), draft(2, '2026-12-19T10:01:00Z', null), draft(3, '2026-12-19T10:02:00Z', null, 8)]
    expect(artifactDrafts(items, 7).map((p) => p.id)).toEqual([2, 1])
    expect(artifactDrafts(items, null)).toEqual([])
  })
})
