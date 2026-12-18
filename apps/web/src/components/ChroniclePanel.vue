<script setup lang="ts">
// 世界镇志：每座岛的第一座住宅、开张、第一笔成交。点条目去那座岛。
import { onMounted, ref } from 'vue'
import { ApiError, type ChronicleItem, LIST_PAGE, api } from '../api'

const emit = defineEmits<{ navigate: [islandId: number] }>()

const items = ref<ChronicleItem[] | null>(null)
const more = ref(false)
const error = ref('')

const BADGE: Record<ChronicleItem['type'], string> = {
  first_home: '安家',
  first_shop: '开张',
  first_sale: '首单',
}

async function load(before?: number) {
  error.value = ''
  try {
    const page = (await api.chronicle(before)).items
    items.value = before ? [...(items.value ?? []), ...page] : page
    more.value = page.length === LIST_PAGE
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : '镇志加载失败'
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
    <p v-else-if="items === null" class="muted">加载中…</p>
    <p v-else-if="!items.length" class="muted">镇上还没有值得记下的第一次。</p>
    <ol v-if="items?.length" class="list">
      <li v-for="it in items" :key="it.eventId">
        <span class="badge">{{ BADGE[it.type] }}</span>
        <button class="link" :title="`去 ${it.ownerNickname} 的岛`" @click="emit('navigate', it.islandId)">{{ it.text }}</button><br />
        <span class="muted">{{ when(it.occurredAt) }}</span>
      </li>
    </ol>
    <button v-if="more" class="btn ghost more" @click="loadMore">更早的</button>
  </div>
</template>

<style scoped>
.list { list-style: none; padding: 0; margin: 0; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); overflow-wrap: anywhere; }
.list .link { text-align: left; }
.badge { display: inline-block; margin-right: 6px; padding: 1px 6px; background: var(--accent); color: var(--btn-ink); }
.more { margin-top: 10px; }
</style>
