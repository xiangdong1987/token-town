<script setup lang="ts">
// 签名簿：本岛留言（新到旧，纯文本）。成员可留言、举报；岛主可隐藏。回放时只读。
import { ref, watch } from 'vue'
import { ApiError, type GuestbookItem, LIST_PAGE, api, newKey, textLength } from '../api'
import { t } from '../i18n'

const MAX = 120

const props = defineProps<{
  islandId: number
  isOwner: boolean
  /** 岛上有店才能留言。 */
  hasShop: boolean
  /** 回放中：隐藏一切写操作。 */
  readOnly: boolean
  /** 变化时重读（例如收到本岛的实时通知）。 */
  refresh: number
}>()
const emit = defineEmits<{ notice: [text: string] }>()

const items = ref<GuestbookItem[] | null>(null)
const more = ref(false)
const error = ref('')
const text = ref('')
// 幂等键：同一段文字的重试复用，改了文字就换新键
const key = ref(newKey())
const sending = ref(false)
const sendError = ref('')
const reported = ref(new Set<number>())
const busyId = ref<number | null>(null)

async function load() {
  error.value = ''
  try {
    const page = (await api.guestbook(props.islandId)).items
    items.value = page
    more.value = page.length === LIST_PAGE
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('guestbook.loadFailed')
  }
}

async function loadMore() {
  const list = items.value
  if (!list?.length) return
  try {
    const page = (await api.guestbook(props.islandId, list[list.length - 1].id)).items
    items.value = [...list, ...page]
    more.value = page.length === LIST_PAGE
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('guestbook.loadFailed')
  }
}

watch(
  () => props.islandId,
  () => {
    items.value = null
    text.value = ''
    sendError.value = ''
    reported.value = new Set()
    void load()
  },
  { immediate: true },
)
watch(() => props.refresh, load)
watch(text, () => {
  key.value = newKey()
  sendError.value = ''
})

async function send() {
  const n = textLength(text.value)
  if (n < 1 || n > MAX || sending.value) return
  sending.value = true
  sendError.value = ''
  try {
    await api.leaveMessage(key.value, props.islandId, text.value)
    text.value = ''
    emit('notice', t('guestbook.sent'))
    await load()
  } catch (e) {
    if (e instanceof ApiError) {
      sendError.value = e.code === 'SHOP_NOT_FOUND' ? t('guestbook.noShopSend') : e.message
      key.value = newKey()
    } else {
      sendError.value = t('guestbook.netSend')
    }
  } finally {
    sending.value = false
  }
}

async function hide(it: GuestbookItem) {
  if (busyId.value !== null) return
  busyId.value = it.id
  try {
    await api.hideMessage(newKey(), it.id)
    emit('notice', t('guestbook.hidden'))
    // 隐藏不改岛的版本，不会有实时通知，自己重读
    await load()
  } catch (e) {
    emit('notice', e instanceof ApiError ? e.message : t('common.networkLater'))
  } finally {
    busyId.value = null
  }
}

async function report(it: GuestbookItem) {
  if (busyId.value !== null) return
  busyId.value = it.id
  try {
    await api.report(newKey(), it.id)
    reported.value = new Set(reported.value).add(it.id)
    emit('notice', t('guestbook.reportedNotice'))
  } catch (e) {
    emit('notice', e instanceof ApiError ? e.message : t('common.networkLater'))
  } finally {
    busyId.value = null
  }
}

function when(at: string): string {
  return at.replace('T', ' ').replace(/:\d\dZ$/, '')
}
</script>

<template>
  <section data-testid="guestbook">
    <h3>{{ t('guestbook.title') }}</h3>
    <p v-if="readOnly" class="muted" data-testid="guestbook-replay-note">{{ t('guestbook.replayNote') }}</p>
    <p v-if="!hasShop" class="muted">{{ t('guestbook.noShop') }}</p>

    <form v-if="hasShop && !readOnly" class="compose" @submit.prevent="send">
      <label>
        {{ t('guestbook.prompt', { max: MAX }) }}
        <input v-model="text" :maxlength="MAX + 20" :placeholder="t('guestbook.placeholder')" data-testid="message-input" />
      </label>
      <div class="row">
        <span class="muted" :class="{ over: textLength(text) > MAX }">{{ textLength(text) }} / {{ MAX }}</span>
        <button class="btn" :disabled="sending || textLength(text) < 1 || textLength(text) > MAX" data-testid="send-message">{{ t('guestbook.send') }}</button>
      </div>
      <p v-if="sendError" class="error">{{ sendError }}</p>
    </form>

    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="items === null" class="muted">{{ t('common.loading') }}</p>
    <p v-else-if="!items.length && hasShop" class="muted">{{ t('guestbook.empty') }}</p>
    <ul v-if="items?.length" class="list">
      <li v-for="it in items" :key="it.id" :class="{ hidden: it.hidden }">
        <span class="muted">{{ it.author }} · {{ when(it.createdAt) }}</span><br />
        <span class="text">{{ it.text }}</span>
        <span v-if="!readOnly && !it.hidden" class="ops">
          <button v-if="isOwner" class="link" :disabled="busyId === it.id" @click="hide(it)">{{ t('guestbook.hide') }}</button>
          <span v-if="reported.has(it.id)" class="muted">{{ t('guestbook.reported') }}</span>
          <button v-else class="link" :disabled="busyId === it.id" @click="report(it)">{{ t('guestbook.report') }}</button>
        </span>
      </li>
    </ul>
    <button v-if="more" class="btn ghost more" @click="loadMore">{{ t('guestbook.more') }}</button>
  </section>
</template>

<style scoped>
.compose label { margin-top: 0; }
.compose .row { display: flex; justify-content: space-between; align-items: center; margin-top: 6px; }
.over { color: var(--bad); opacity: 1; }
.list { list-style: none; padding: 0; margin: 10px 0 0; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); overflow-wrap: anywhere; }
.list li.hidden .text { opacity: .6; }
.text { white-space: pre-wrap; }
.ops { display: flex; gap: 12px; justify-content: flex-end; margin-top: 2px; }
.more { margin-top: 10px; }
</style>
