<script setup lang="ts">
// 世界镇志：每座岛的第一座住宅、开张、第一笔成交。点条目去那座岛。
import { onMounted, ref } from 'vue'
import { ApiError, type ChronicleItem, LIST_PAGE, api } from '../api'
import { t } from '../i18n'
import type { MessageKey } from '../locales'

const emit = defineEmits<{ navigate: [islandId: number] }>()

const items = ref<ChronicleItem[] | null>(null)
const more = ref(false)
const error = ref('')

const BADGE: Record<ChronicleItem['type'], MessageKey> = {
  first_home: 'panels.badgeFirstHome',
  first_shop: 'panels.badgeFirstShop',
  first_sale: 'panels.badgeFirstSale',
}

async function load(before?: number) {
  error.value = ''
  try {
    const page = (await api.chronicle(before)).items
    items.value = before ? [...(items.value ?? []), ...page] : page
    more.value = page.length === LIST_PAGE
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('panels.chronicleFailed')
  }
}

function loadMore() {
  const list = items.value
  if (list?.length) void load(list[list.length - 1].eventId)
}

onMounted(() => load())

function when(at: string): string {
  return at.replace('T', ' ').replace(/:\d\dZ$/, '')
}
</script>

<template>
  <div data-testid="chronicle">
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="items === null" class="muted">{{ t('common.loading') }}</p>
    <p v-else-if="!items.length" class="muted">{{ t('panels.chronicleEmpty') }}</p>
    <ol v-if="items?.length" class="list">
      <li v-for="it in items" :key="it.eventId">
        <span class="badge">{{ t(BADGE[it.type]) }}</span>
        <button class="link" :title="t('panels.goToIsland', { name: it.ownerNickname })" @click="emit('navigate', it.islandId)">{{ it.text }}</button><br />
        <span class="muted">{{ when(it.occurredAt) }}</span>
      </li>
    </ol>
    <button v-if="more" class="btn ghost more" @click="loadMore">{{ t('panels.earlier') }}</button>
  </div>
</template>

<style scoped>
.list { list-style: none; padding: 0; margin: 0; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); overflow-wrap: anywhere; }
.list .link { text-align: left; }
.badge { display: inline-block; margin-right: 6px; padding: 1px 6px; border-radius: var(--r-chip); background: var(--accent); color: var(--btn-ink); }
.more { margin-top: 10px; }
</style>
