<script setup lang="ts">
// 背包：本人买到的纪念品（成交当时的快照），点击回访卖家的岛。
import { ref, watch } from 'vue'
import { ApiError, type InventoryItem, api } from '../api'
import { ICON_URL } from '../sprites'

/** refresh 变化时重新读取（例如刚买到东西）。 */
const props = defineProps<{ refresh: number }>()
const emit = defineEmits<{ navigate: [islandId: number] }>()

const items = ref<InventoryItem[] | null>(null)
const error = ref('')

async function load() {
  error.value = ''
  try {
    items.value = (await api.inventory()).items
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : '背包加载失败'
  }
}

watch(() => props.refresh, load, { immediate: true })

function when(at: string): string {
  return at.replace('T', ' ').replace(/:\d\dZ$/, '')
}
</script>

<template>
  <section data-testid="inventory">
    <h3>背包</h3>
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="items === null" class="muted">加载中…</p>
    <p v-else-if="!items.length" class="muted">还没有纪念品。去世界地图逛逛别人的店吧。</p>
    <ul v-else class="list">
      <li v-for="it in items" :key="it.purchaseId">
        <button class="souvenir" :title="`回访 ${it.sellerNickname} 的岛`" @click="emit('navigate', it.sellerIslandId)">
          <img class="pix" :src="ICON_URL(it.icon)" width="32" height="32" alt="" />
          <span class="text">
            {{ it.productName }} · {{ it.price }} 币<br />
            <span class="muted">「{{ it.shopName }}」· 店主 {{ it.sellerNickname }}</span><br />
            <span class="muted">{{ when(it.boughtAt) }}</span>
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
