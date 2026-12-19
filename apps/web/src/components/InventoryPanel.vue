<script setup lang="ts">
// 背包：本人买到的纪念品（成交当时的快照），点击回访卖家的岛并定位到那笔成交。
import { ref, watch } from 'vue'
import { ApiError, type InventoryItem, api } from '../api'
import { bylineOf } from '../contrib'
import { ICON_URL } from '../sprites'
import { t } from '../i18n'

/** refresh 变化时重新读取（例如刚买到东西）。 */
const props = defineProps<{ refresh: number }>()
const emit = defineEmits<{ visit: [item: InventoryItem] }>()

const items = ref<InventoryItem[] | null>(null)
const error = ref('')

async function load() {
  error.value = ''
  try {
    items.value = (await api.inventory()).items
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('panels.inventoryFailed')
  }
}

watch(() => props.refresh, load, { immediate: true })

function when(at: string): string {
  return at.replace('T', ' ').replace(/:\d\dZ$/, '')
}
</script>

<template>
  <section data-testid="inventory">
    <h3>{{ t('panels.inventoryTitle') }}</h3>
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="items === null" class="muted">{{ t('common.loading') }}</p>
    <p v-else-if="!items.length" class="muted">{{ t('panels.inventoryEmpty') }}</p>
    <ul v-else class="list">
      <li v-for="it in items" :key="it.purchaseId">
        <button class="souvenir" :title="t('panels.revisit', { name: it.sellerNickname })" @click="emit('visit', it)">
          <img class="pix" :src="ICON_URL(it.icon)" width="32" height="32" alt="" />
          <span class="text">
            {{ t('panels.itemPrice', { name: it.productName, price: it.price }) }}<br />
            <span class="muted">{{ t('panels.shopOwner', { shop: it.shopName, owner: it.sellerNickname }) }}</span><br />
            <span class="muted">{{ when(it.boughtAt) }}</span><template v-if="bylineOf(it.icon, 'icon')"><br />
            <span class="muted" data-testid="byline">{{ t('kinds.byline', { byline: bylineOf(it.icon, 'icon') ?? '' }) }}</span></template>
          </span>
        </button>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.list { list-style: none; padding: 0; margin: 0; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); }
.souvenir { display: flex; gap: 8px; align-items: flex-start; width: 100%; padding: 2px; text-align: left; background: none; color: var(--ink); }
.souvenir:hover .text { text-decoration: underline; text-underline-offset: 3px; }
.text { min-width: 0; overflow-wrap: anywhere; }
.pix { image-rendering: pixelated; flex: none; }
</style>
