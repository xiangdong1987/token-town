import { decorOf, iconOf, isContrib } from './contrib'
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
