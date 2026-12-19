// 玩家贡献的图标与装饰目录。来自构建时生成的 contrib.generated.json（scripts/contrib.mjs），
// 服务端没有目录接口；目录里没有的 c-… 名字（比如更新的版本里才有的素材）一律按「未知」处理，不报错。
import catalog from './contrib.generated.json'

export interface ContribAsset {
  id: string
  titleZh: string
  titleEn: string
  author: string
  /** 仅装饰有：底座最宽行在贴图里的纵坐标 */
  anchorY?: number
  retired: boolean
}

export const CONTRIB_DECOR: ContribAsset[] = catalog.decor
export const CONTRIB_ICONS: ContribAsset[] = catalog.icons

const PREFIX = 'c-'

/** 对外名字是否写成 c-<id>（含 c-unknown）。 */
export function isContrib(name: string): boolean {
  return name.startsWith(PREFIX)
}

function find(list: ContribAsset[], name: string): ContribAsset | undefined {
  return isContrib(name) ? list.find((a) => a.id === name.slice(PREFIX.length)) : undefined
}

/** 目录里的贡献装饰 / 图标；未收录返回 undefined。 */
export const decorOf = (name: string): ContribAsset | undefined => find(CONTRIB_DECOR, name)
export const iconOf = (name: string): ContribAsset | undefined => find(CONTRIB_ICONS, name)

/** 目录里的贡献素材。装饰与图标共用 c-<id> 写法；不知道是哪一类时装饰优先，调用方知道时请用 decorOf / iconOf。 */
export function contribOf(name: string): ContribAsset | undefined {
  return decorOf(name) ?? iconOf(name)
}

/**
 * 署名文字 `@作者`；内置素材、c-unknown 与目录里没有的返回 null。
 * 只当文本显示，不当 HTML、不做链接。`scope` 指明名字是装饰还是图标（省略则两类都找）。
 */
export function bylineOf(name: string, scope?: 'decor' | 'icon'): string | null {
  const asset = scope === 'decor' ? decorOf(name) : scope === 'icon' ? iconOf(name) : contribOf(name)
  return asset ? `@${asset.author}` : null
}
