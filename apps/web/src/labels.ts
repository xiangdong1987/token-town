import { bylineOf, decorOf, iconOf, isContrib } from './contrib'
import type { Kind } from './api'
import { locale, t } from './i18n'
import type { MessageKey } from './locales'

/** 建筑 / 装饰名：内置走词条，贡献装饰按界面语言取标题，c-unknown 与未收录的显示「未知装饰」。 */
export function kindLabel(kind: Kind): string {
  if (!isContrib(kind)) return t(`kinds.${kind}` as MessageKey)
  const asset = decorOf(kind)
  if (!asset) return t('kinds.unknown')
  return locale.value === 'zh' ? asset.titleZh : asset.titleEn
}

/** 贡献图标名（内置图标的名字在 IslandView 的词条里）；未收录的显示「未知图标」。 */
export function iconLabel(icon: string): string {
  const asset = iconOf(icon)
  if (!asset) return t('kinds.unknownIcon')
  return locale.value === 'zh' ? asset.titleZh : asset.titleEn
}

/** 地图上的店名牌最多 16 个字，超出保留前 15 个字加省略号（完整店名在店铺卡里）。 */
export function shortLabel(name: string): string {
  const chars = [...name]
  return chars.length > 16 ? `${chars.slice(0, 15).join('')}…` : name
}

/** 「由 @作者 绘制」；byline 已带 @。 */
export function bylineText(byline: string): string {
  return t('kinds.byline', { byline })
}

/** 点建筑弹出的信息牌：只有目录里有的贡献装饰（含已下架）才有；内置、c-unknown、未收录返回 null。 */
export function infoSignFor(kind: Kind): { title: string; byline: string } | null {
  const byline = bylineOf(kind, 'decor')
  return byline ? { title: kindLabel(kind), byline } : null
}

/** 被省略号截断的名称的完整文字（title 与 aria-label 用）：名称、署名、价格（有就带上）。 */
export function fullLabel(name: string, byline: string | null, price?: number): string {
  return [price === undefined ? name : `${name} · ${price}`, byline].filter(Boolean).join(' ')
}
