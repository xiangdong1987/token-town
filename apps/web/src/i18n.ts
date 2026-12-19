// 双语支持：中文（默认）与英文。界面文字一律经 t() 取用，词条按区域放在 locales/ 下。
import { ref, watch } from 'vue'
import { messages, type MessageKey } from './locales'

export type Locale = 'zh' | 'en'
export const LOCALES: readonly Locale[] = ['zh', 'en']
const STORAGE_KEY = 'tt.locale'

/** 词条里的占位符 {name} 由 params 替换。 */
export type Params = Record<string, string | number>

/** 首次访问：浏览器语言含中文用中文，否则英文；之后以玩家手动选择为准。 */
export function detectLocale(saved: string | null, languages: readonly string[]): Locale {
  if (saved === 'zh' || saved === 'en') return saved
  if (languages.length === 0) return 'zh'
  return languages.some((l) => l.toLowerCase().startsWith('zh')) ? 'zh' : 'en'
}

function readSaved(): string | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage.getItem(STORAGE_KEY)
  } catch {
    return null
  }
}

function browserLanguages(): readonly string[] {
  if (typeof navigator === 'undefined') return []
  return navigator.languages?.length ? navigator.languages : navigator.language ? [navigator.language] : []
}

/** 当前语言（响应式）：模板里调用 t() 会随之重绘。 */
export const locale = ref<Locale>(detectLocale(readSaved(), browserLanguages()))

export function setLocale(next: Locale, persist = true) {
  locale.value = next
  if (!persist) return
  try {
    localStorage.setItem(STORAGE_KEY, next)
  } catch {
    // 隐私模式等不能写存储时，只在本次访问生效
  }
}

export function format(template: string, params?: Params): string {
  if (!params) return template
  return template.replace(/\{(\w+)\}/g, (m, name: string) => (Object.hasOwn(params, name) ? String(params[name]) : m))
}

/** 取当前语言的词条。 */
export function t(key: MessageKey, params?: Params): string {
  return format(messages[locale.value][key] ?? messages.zh[key] ?? key, params)
}

/** 词条存在时翻译，否则返回 null（给错误码等开放集合用）。 */
export function tMaybe(key: string, params?: Params): string | null {
  const table = messages[locale.value] as Record<string, string>
  return Object.hasOwn(table, key) ? format(table[key], params) : null
}

/** 同步 <html lang> 与页面标题。 */
export function bindDocumentLocale() {
  if (typeof document === 'undefined') return
  watch(
    locale,
    (l) => {
      document.documentElement.lang = l === 'zh' ? 'zh-CN' : 'en'
    },
    { immediate: true },
  )
}
