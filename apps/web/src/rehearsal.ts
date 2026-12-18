// 演练：店主在自己店里看一次「客人来买」的流程。纯文字步骤，只在浏览器里展示，
// 不调用任何写接口，也不描述余额或库存的变化（游戏设计 §1）。
import type { Listing } from './api'

export interface RehearsalStep {
  /** 每一步都带「演练」角标。 */
  label: '演练'
  text: string
}

export function rehearse(listing: Pick<Listing, 'name' | 'price' | 'stock'>, shopName?: string | null): RehearsalStep[] {
  const shop = shopName ? `「${shopName}」` : '你的店'
  const steps = [`演练开始：一位教学客人走进${shop}，来到柜台前`]
  if (listing.stock < 1) {
    steps.push(`演练：客人看到 ${listing.name} 显示「已售罄」，这次买不了`)
    steps.push('演练结束：没有发生真实交易。补货后真顾客才能买到')
  } else {
    steps.push(`演练：客人看到 ${listing.name} · ${listing.price} 币，货架上有 ${listing.stock} 件`)
    steps.push(`演练：客人点「购买」，确认框写着 卖家 你 · 单价 ${listing.price} 币 · 数量 1 · 总价 ${listing.price} 币`)
    steps.push('演练：客人确认购买（演练，不扣库存、不入账）')
    steps.push('演练结束：没有发生真实交易。真顾客来买时，成交会记进岛史')
  }
  return steps.map((text) => ({ label: '演练', text }))
}
