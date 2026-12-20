<script setup lang="ts">
// 购买确认框（游戏设计 §3）：写明卖家、单价、数量 1、总价。
// 幂等键与请求参数在框打开时定下，直到成交或玩家关闭；网络中断可用同一键、同一参数再点。
// 价格或名称变化时重新取参数并换新键，让玩家再确认一次。
import { computed, ref } from 'vue'
import { ApiError, type BuyResult, type Island, api, newKey } from '../api'
import { t } from '../i18n'
import { bylineOf } from '../contrib'
import { ICON_URL } from '../sprites'

const props = defineProps<{
  island: Island
  balance: number
  /** 重新读取岛屿；返回最新数据。 */
  reload: () => Promise<Island | null>
}>()
const emit = defineEmits<{ close: []; uncertain: []; bought: [result: BuyResult, productName: string] }>()

interface Offer {
  listingId: number
  listingVersion: number
  price: number
  name: string
  icon: string
}

function offerOf(i: Island): Offer | null {
  const s = i.shop
  if (!s?.listing || s.listingId == null || s.listingVersion == null) return null
  return { listingId: s.listingId, listingVersion: s.listingVersion, price: s.listing.price, name: s.listing.name, icon: s.listing.icon }
}

const offer = ref<Offer | null>(offerOf(props.island))
const key = ref(newKey())
const busy = ref(false)
/** 最近一次确认以网络错误结束：购买可能已成交。 */
const uncertain = ref(false)
const reason = ref('')
/** 商品没了或卖完了：不能再确认。 */
const blocked = ref(offer.value == null || (props.island.shop?.listing?.stock ?? 0) < 1)
if (blocked.value) reason.value = offer.value ? t('shop.soldOut') : t('shop.noListing')

const shopName = computed(() => props.island.shop?.name ?? '')
const stock = computed(() => props.island.shop?.listing?.stock ?? 0)

async function confirm() {
  const o = offer.value
  if (!o || busy.value || blocked.value) return
  busy.value = true
  reason.value = ''
  uncertain.value = false
  try {
    const r = await api.buy(key.value, o.listingId, o.listingVersion, o.price)
    emit('bought', r, o.name)
  } catch (e) {
    await onError(e, o)
  } finally {
    busy.value = false
  }
}

function close() {
  if (uncertain.value) emit('uncertain')
  emit('close')
}

async function onError(e: unknown, old: Offer) {
  if (!(e instanceof ApiError) || e.code === 'NETWORK') {
    uncertain.value = true
    // 键和参数都不变：服务端若已成交，会原样返回上次的结果，不会重复扣款
    reason.value = t('shop.netBuy')
    return
  }
  switch (e.code) {
    case 'NAME_CHANGED':
    case 'PRICE_CHANGED': {
      const fresh = await props.reload()
      const next = fresh ? offerOf(fresh) : null
      if (!next) {
        offer.value = null
        blocked.value = true
        reason.value = t('shop.delisted')
        return
      }
      offer.value = next
      key.value = newKey()
      reason.value = e.code === 'NAME_CHANGED' ? e.message : t('shop.priceChanged', { old: old.price, new: next.price })
      if ((fresh?.shop?.listing?.stock ?? 0) < 1) {
        blocked.value = true
        reason.value = t('shop.soldOut')
      }
      return
    }
    case 'SOLD_OUT':
      blocked.value = true
      reason.value = t('shop.soldOutLast')
      await props.reload()
      return
    case 'LISTING_NOT_FOUND':
      blocked.value = true
      reason.value = t('shop.delisted')
      await props.reload()
      return
    case 'INSUFFICIENT_FUNDS':
      reason.value = e.message
      return
    default:
      reason.value = e.message
  }
}
</script>

<template>
  <div class="scrim" @click.self="close">
    <div class="pixel-box dialog" role="dialog" aria-modal="true" aria-labelledby="buy-title" data-testid="buy-dialog">
      <h3 id="buy-title">{{ t('shop.title') }}</h3>
      <p class="muted">{{ t('shop.seller', { name: island.owner.nickname, shop: shopName }) }}</p>
      <div v-if="offer" class="goods">
        <img class="pix" :src="ICON_URL(offer.icon)" width="64" height="64" alt="" />
        <div>
          <p class="name">{{ offer.name }}</p>
          <p class="muted">{{ t('shop.stockLeft', { n: stock }) }}</p>
          <p v-if="bylineOf(offer.icon, 'icon')" class="muted byline" data-testid="byline">{{ t('kinds.byline', { byline: bylineOf(offer.icon, 'icon') ?? '' }) }}</p>
        </div>
      </div>
      <dl v-if="offer" class="bill">
        <dt>{{ t('shop.unitPrice') }}</dt><dd>{{ t('shop.coins', { n: offer.price }) }}</dd>
        <dt>{{ t('shop.qty') }}</dt><dd>1</dd>
        <dt>{{ t('shop.total') }}</dt><dd data-testid="buy-total">{{ t('shop.coins', { n: offer.price }) }}</dd>
        <dt>{{ t('shop.balance') }}</dt><dd>{{ t('shop.coins', { n: balance }) }}</dd>
      </dl>
      <p class="muted">{{ t('shop.serverNote') }}</p>
      <p v-if="reason" class="error" data-testid="buy-reason">{{ reason }}</p>
      <div class="actions">
        <button class="btn" :disabled="busy || blocked || !offer" data-testid="buy-confirm" @click="confirm">
          {{ busy ? t('shop.buying') : offer ? t('shop.confirmCost', { price: offer.price }) : t('shop.confirm') }}
        </button>
        <button class="btn ghost" @click="close">{{ t('shop.close') }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.scrim { position: fixed; inset: 0; z-index: 10; display: grid; place-items: center; padding: 20px; background: rgb(20 12 6 / 45%); animation: fade-in .14s ease-out; }
.dialog { width: 100%; max-width: 320px; padding: 16px 18px; font-size: 12px; line-height: 1.6; animation: pop-in .14s ease-out; }
.dialog h3 { font-size: 24px; color: var(--btn); }
.goods { display: flex; gap: 10px; align-items: center; margin: 8px 0; }
.goods p { margin: 0; }
.goods > div { min-width: 0; overflow-wrap: anywhere; }
.goods .name { font-size: 24px; }
.pix { image-rendering: pixelated; }
.bill { display: grid; grid-template-columns: auto 1fr; gap: 2px 12px; margin: 8px 0; padding: 8px 0; border-top: 2px dashed var(--slot-line); border-bottom: 2px dashed var(--slot-line); }
.bill dt { opacity: .7; }
.bill dd { margin: 0; text-align: right; }
.actions { margin-top: 12px; display: flex; gap: 12px; }
</style>
