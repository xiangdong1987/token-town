// 演练：店主在自己店里看一次「客人来买」的流程。纯文字步骤，只在浏览器里展示，
// 不调用任何写接口，也不描述余额或库存的变化（游戏设计 §1）。
import type { Listing } from './api'
import { t } from './i18n'

export interface RehearsalStep {
  /** 每一步都带「演练」角标。 */
  label: string
  text: string
}

export function rehearse(listing: Pick<Listing, 'name' | 'price' | 'stock'>, shopName?: string | null): RehearsalStep[] {
  const shop = shopName ? t('history.quote', { name: shopName }) : t('panels.rehearsalYourShop')
  const steps = [t('panels.rehearsalStart', { shop })]
  if (listing.stock < 1) {
    steps.push(t('panels.rehearsalSoldOut', { name: listing.name }))
    steps.push(t('panels.rehearsalSoldOutEnd'))
  } else {
    steps.push(t('panels.rehearsalSee', { name: listing.name, price: listing.price, stock: listing.stock }))
    steps.push(t('panels.rehearsalClick', { price: listing.price }))
    steps.push(t('panels.rehearsalConfirm'))
    steps.push(t('panels.rehearsalEnd'))
  }
  const label = t('panels.rehearsalLabel')
  return steps.map((text) => ({ label, text }))
}
