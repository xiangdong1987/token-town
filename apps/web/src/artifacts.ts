// 岛上作品（docs/island-artifacts.md P0）：展位、响应校验、PNG 检查、安全 Markdown 子集。纯函数，可单测。
//
// 作品正文来自 AI / 其他玩家，一律按不可信数据处理：
// - 只用文本插值显示，绝不 v-html；
// - PNG 只在通过签名与尺寸检查后才拼成 data: URL 交给 <img>；
// - Markdown 解析成结构化节点，原始 HTML 原样当文字，链接只留文字，图片不加载；
// - HTML 小应用在隔离环境验收前不执行，只显示转义后的源码。
import type { Artifact, ArtifactFormat, ArtifactState, Building } from './api'

export const ARTIFACT_FORMATS: readonly ArtifactFormat[] = ['png', 'markdown', 'html']
/** 单份 content 上限：64 KiB（PNG 按解码后字节，其余按 UTF-8 字节）。 */
export const ARTIFACT_MAX_BYTES = 64 * 1024
/** PNG 边长上限。 */
export const ARTIFACT_MAX_SIDE = 512
export const TITLE_MAX = 40
export const DESCRIPTION_MAX = 160
/** 交互作品的隔离运行环境是否已验收开放。未开放时只给源码预览。 */
export const ARTIFACT_RUNTIME_ENABLED = false

/** 地图牌子上的类型图标。 */
export const FORMAT_ICON: Record<ArtifactFormat, string> = { png: '🖼', markdown: '📝', html: '🎮' }

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v)
}

function isFormat(v: unknown): v is ArtifactFormat {
  return typeof v === 'string' && (ARTIFACT_FORMATS as readonly string[]).includes(v)
}

/** 校验并收窄单个作品对象；形状不对返回 null。 */
export function parseArtifact(v: unknown): Artifact | null {
  if (!isRecord(v)) return null
  const { title, description, format, content, x, y } = v
  if (typeof title !== 'string' || typeof description !== 'string' || typeof content !== 'string') return null
  if (!isFormat(format) || !Number.isInteger(x) || !Number.isInteger(y)) return null
  return { title, description, format, content, x: x as number, y: y as number }
}

/** 校验 GET /artifact 与 /artifact/withdraw 的响应；形状不对抛错（按读取失败处理）。 */
export function parseArtifactState(v: unknown): ArtifactState {
  if (!isRecord(v) || !Number.isInteger(v.revision) || (v.revision as number) < 0) throw new Error('bad artifact response')
  if (v.artifact === null) return { revision: v.revision as number, artifact: null }
  const artifact = parseArtifact(v.artifact)
  if (!artifact) throw new Error('bad artifact response')
  return { revision: v.revision as number, artifact }
}

/** 展位：按 y、x 升序的第一栋工作室；没有工作室为 null。 */
export function exhibitSite(buildings: readonly Building[]): { x: number; y: number } | null {
  let best: Building | null = null
  for (const b of buildings) {
    if (b.kind !== 'studio') continue
    if (!best || b.y < best.y || (b.y === best.y && b.x < best.x)) best = b
  }
  return best ? { x: best.x, y: best.y } : null
}

/**
 * 牌子挂在哪：服务端给的坐标上正好有工作室就挂那里；否则（地图与作品读取时刻不同、搬迁中）
 * 挂到当前展位。一栋工作室都没有就不显示。
 */
export function signAnchor(buildings: readonly Building[], x: number, y: number): { x: number; y: number } | null {
  if (buildings.some((b) => b.kind === 'studio' && b.x === x && b.y === y)) return { x, y }
  return exhibitSite(buildings)
}

/** 地图上的一块作品牌。draft：岛主自己的「待预览」气泡。 */
export interface ArtifactSign {
  x: number
  y: number
  format: ArtifactFormat
  /** 牌子上的短标题（完整标题在作品卡里）。 */
  label: string
  draft: boolean
}

/** 牌子短标题：最多 8 个字，超出保留前 7 个字加省略号。 */
export function signLabel(title: string): string {
  const chars = [...title.trim()]
  return chars.length > 8 ? `${chars.slice(0, 7).join('')}…` : chars.join('')
}

export interface DraftRef {
  x: number
  y: number
  format: ArtifactFormat
  title: string
}

/**
 * 当前地图应显示的作品牌。回放中一律不显示（不把今天的作品放进过去的岛史）。
 * 同一位置最多一块公开牌、一块草稿牌（草稿取最新的一份）。
 */
export function artifactSigns(opts: {
  buildings: readonly Building[]
  artifact: Artifact | null
  drafts: readonly DraftRef[]
  replaying: boolean
}): ArtifactSign[] {
  if (opts.replaying) return []
  const out: ArtifactSign[] = []
  const a = opts.artifact
  if (a) {
    const at = signAnchor(opts.buildings, a.x, a.y)
    if (at) out.push({ ...at, format: a.format, label: signLabel(a.title), draft: false })
  }
  const d = opts.drafts[0]
  if (d) {
    const at = signAnchor(opts.buildings, d.x, d.y)
    if (at) out.push({ ...at, format: d.format, label: signLabel(d.title), draft: true })
  }
  return out
}

/** UTF-8 字节数。 */
export function utf8Bytes(s: string): number {
  return new TextEncoder().encode(s).length
}

/** 字节数给人看：1023 B / 1.5 KiB。 */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`
  return `${(n / 1024).toFixed(1)} KiB`
}

/** 作品正文的字节数（PNG 为解码后）。 */
export function contentBytes(a: Pick<Artifact, 'format' | 'content'>): number {
  if (a.format !== 'png') return utf8Bytes(a.content)
  const s = a.content
  const pad = s.endsWith('==') ? 2 : s.endsWith('=') ? 1 : 0
  return Math.max(0, Math.floor((s.length * 3) / 4) - pad)
}

const B64 = /^[A-Za-z0-9+/]+={0,2}$/
const PNG_SIG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]

export interface PngInfo {
  width: number
  height: number
  bytes: number
}

/**
 * 检查纯 base64 PNG：签名、首块 IHDR、尾块 IEND、边长 1–512、解码后不超过 64 KiB。
 * 不合格返回 null（不显示图片）。只用于显示前把关，权威校验在服务端。
 */
export function inspectPng(b64: string): PngInfo | null {
  if (!b64 || b64.length % 4 !== 0 || !B64.test(b64)) return null
  if (b64.length > Math.ceil(ARTIFACT_MAX_BYTES / 3) * 4) return null
  let bin: string
  try {
    bin = atob(b64)
  } catch {
    return null
  }
  if (bin.length > ARTIFACT_MAX_BYTES || bin.length < 8 + 25 + 12) return null
  const at = (i: number) => bin.charCodeAt(i)
  for (let i = 0; i < 8; i++) if (at(i) !== PNG_SIG[i]) return null
  const u32 = (i: number) => ((at(i) << 24) | (at(i + 1) << 16) | (at(i + 2) << 8) | at(i + 3)) >>> 0
  if (u32(8) !== 13 || bin.slice(12, 16) !== 'IHDR') return null
  const width = u32(16)
  const height = u32(20)
  if (width < 1 || height < 1 || width > ARTIFACT_MAX_SIDE || height > ARTIFACT_MAX_SIDE) return null
  if (bin.slice(-8, -4) !== 'IEND') return null
  return { width, height, bytes: bin.length }
}

/** 通过检查的 PNG 才给 data: URL；否则 null。 */
export function pngDataUrl(b64: string): string | null {
  return inspectPng(b64) ? `data:image/png;base64,${b64}` : null
}

// ---- 安全 Markdown 子集 ----

export type MdInline =
  | { t: 'text' | 'strong' | 'em' | 'code'; text: string }
  /** 图片不加载，只留说明文字。 */
  | { t: 'image'; text: string }

export type MdBlock =
  | { t: 'h'; level: 1 | 2 | 3; inl: MdInline[] }
  | { t: 'p'; inl: MdInline[] }
  | { t: 'ul' | 'ol'; items: MdInline[][] }
  | { t: 'quote'; inl: MdInline[] }
  | { t: 'code'; text: string }
  | { t: 'hr' }

const INLINE =
  /`([^`\n]+)`|\*\*([^*\n]+?)\*\*|__([^_\n]+?)__|\*([^*\s][^*\n]*?)\*|(?<![\p{L}\p{N}_])_([^_\s][^_\n]*?)_(?![\p{L}\p{N}_])|!\[([^\]\n]*)\]\([^)\n]*\)|\[([^\]\n]+)\]\([^)\n]*\)/gu

/** 行内：`代码`、**粗体**、*斜体*；链接只留文字，图片换成说明。其余（包括 HTML 标签）都是文字。 */
export function parseInline(src: string): MdInline[] {
  const out: MdInline[] = []
  const push = (n: MdInline) => {
    const last = out[out.length - 1]
    if (n.t === 'text' && last?.t === 'text') last.text += n.text
    else if (n.t !== 'text' || n.text) out.push(n)
  }
  let pos = 0
  for (const m of src.matchAll(INLINE)) {
    const i = m.index ?? 0
    push({ t: 'text', text: src.slice(pos, i) })
    if (m[1] !== undefined) push({ t: 'code', text: m[1] })
    else if (m[2] !== undefined || m[3] !== undefined) push({ t: 'strong', text: m[2] ?? m[3] })
    else if (m[4] !== undefined || m[5] !== undefined) push({ t: 'em', text: m[4] ?? m[5] })
    else if (m[6] !== undefined) push({ t: 'image', text: m[6] })
    else push({ t: 'text', text: m[7] })
    pos = i + m[0].length
  }
  push({ t: 'text', text: src.slice(pos) })
  return out
}

const FENCE = /^\s*(```|~~~)/
const HEADING = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/
const RULE = /^\s{0,3}([-*_])(\s*\1){2,}\s*$/
const UL = /^\s*[-*+]\s+(.*)$/
const OL = /^\s*\d{1,9}[.)]\s+(.*)$/
const QUOTE = /^\s{0,3}>\s?(.*)$/

/** 解析安全子集：标题、段落、有序 / 无序列表、引用、代码块、分隔线。 */
export function parseMarkdown(src: string): MdBlock[] {
  const lines = src.replace(/\r\n?/g, '\n').split('\n')
  const out: MdBlock[] = []
  let para: string[] = []
  let quote: string[] = []
  const flush = () => {
    if (para.length) out.push({ t: 'p', inl: parseInline(para.join('\n')) })
    if (quote.length) out.push({ t: 'quote', inl: parseInline(quote.join('\n')) })
    para = []
    quote = []
  }
  const addItem = (t: 'ul' | 'ol', text: string) => {
    const last = out[out.length - 1]
    if (last && last.t === t && !para.length && !quote.length) last.items.push(parseInline(text))
    else {
      flush()
      out.push({ t, items: [parseInline(text)] })
    }
  }
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    const fence = FENCE.exec(line)
    if (fence) {
      flush()
      const body: string[] = []
      for (i++; i < lines.length && !lines[i].trimStart().startsWith(fence[1]); i++) body.push(lines[i])
      out.push({ t: 'code', text: body.join('\n') })
      continue
    }
    if (!line.trim()) {
      flush()
      // 空行打断列表
      out.push({ t: 'p', inl: [] })
      continue
    }
    let m: RegExpExecArray | null
    if ((m = HEADING.exec(line))) {
      flush()
      out.push({ t: 'h', level: Math.min(3, m[1].length) as 1 | 2 | 3, inl: parseInline(m[2]) })
    } else if (RULE.test(line)) {
      flush()
      out.push({ t: 'hr' })
    } else if ((m = UL.exec(line))) addItem('ul', m[1])
    else if ((m = OL.exec(line))) addItem('ol', m[1])
    else if ((m = QUOTE.exec(line))) {
      if (para.length) flush()
      quote.push(m[1])
    } else {
      if (quote.length) flush()
      para.push(line.trim())
    }
  }
  flush()
  // 去掉为打断列表插入的空段落
  return out.filter((b) => b.t !== 'p' || b.inl.length > 0)
}

// ---- 读取顺序 ----

/**
 * 作品读取的先后：只采用最新一次读取、且仍是当前岛的结果；同一座岛的版本只进不退，
 * 迟到的旧响应（比如撤展前发出的读取）直接丢弃。
 */
export class ArtifactFeed {
  private gen = 0
  private held = new Map<number, number>()

  /** 发起一次读取，返回其编号。 */
  begin(): number {
    return ++this.gen
  }

  /** 这次读取是否仍是最新一次（读取失败时决定要不要提示）。 */
  isCurrent(gen: number): boolean {
    return gen === this.gen
  }

  /** 作废所有进行中的读取（切岛时）。 */
  cancel(): void {
    this.gen++
  }

  /** 读取结果是否可用；可用则记下版本。 */
  accept(gen: number, islandId: number, currentIslandId: number, state: ArtifactState): boolean {
    if (gen !== this.gen) return false
    return this.offer(islandId, currentIslandId, state)
  }

  /** 写操作（撤展）的返回：不看读取编号，只看岛与版本。 */
  offer(islandId: number, currentIslandId: number, state: ArtifactState): boolean {
    if (islandId !== currentIslandId) return false
    if (state.revision < (this.held.get(islandId) ?? -1)) return false
    this.held.set(islandId, state.revision)
    return true
  }
}
