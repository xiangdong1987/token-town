<script setup lang="ts">
import { onMounted, ref } from 'vue'
import {
  ApiError,
  api,
  canRestore,
  canTakedown,
  formatTime,
  newKey,
  previewError,
  wonderPreviewUrl,
  wonderStateLabel,
  type Wonder,
  type WonderFilter,
} from '../api'

defineProps<{ canAct: boolean }>()
const emit = defineEmits<{ expired: [] }>()

const FILTERS: { value: WonderFilter; label: string }[] = [
  { value: 'all', label: '全部' },
  { value: 'reported', label: '被举报' },
  { value: 'hidden', label: '已下架' },
]

const filter = ref<WonderFilter>('all')
const wonders = ref<Wonder[]>([])
const nextBefore = ref<number | null>(null)
const loading = ref(false)
const error = ref('')
/** 效果图加载失败的奇观。 */
const noImage = ref(new Set<number>())

// 连续切换筛选时，只认最后一次请求的结果。
let latest = 0

async function load(before?: number) {
  const seq = ++latest
  loading.value = true
  error.value = ''
  try {
    const r = await api.wonders(filter.value, before)
    if (seq !== latest) return
    // 整页重新加载时，之前加载失败的效果图再试一次。
    if (!before) noImage.value.clear()
    wonders.value = before ? [...wonders.value, ...r.wonders] : r.wonders
    nextBefore.value = r.nextBefore
  } catch (e) {
    if (seq !== latest) return
    if (e instanceof ApiError && e.status === 401) emit('expired')
    else error.value = e instanceof Error ? e.message : String(e)
  } finally {
    if (seq === latest) loading.value = false
  }
}
onMounted(() => load())

function choose(value: WonderFilter) {
  filter.value = value
  wonders.value = []
  nextBefore.value = null
  target.value = null
  load()
}

// 处置表单。同一次填写用同一个幂等键，网络重试不会重复执行；重新打开换新键。
const target = ref<{ wonder: Wonder; type: 'takedown' | 'restore' } | null>(null)
const reason = ref('')
const key = ref(newKey())
const busy = ref(false)
const formError = ref('')

function open(wonder: Wonder, type: 'takedown' | 'restore') {
  target.value = { wonder, type }
  reason.value = ''
  formError.value = ''
  key.value = newKey()
}

async function submit() {
  if (!target.value || !reason.value.trim()) return
  const { wonder, type } = target.value
  const verb = type === 'takedown' ? '下架' : '恢复'
  const body = { type, wonderId: wonder.id, reason: reason.value.trim() }
  if (!confirm(`确认${verb}奇观「${wonder.title}」（#${wonder.id}）？\n原因：${body.reason}\n此操作会永久记录。`))
    return
  busy.value = true
  formError.value = ''
  try {
    await api.act(body, key.value)
    target.value = null
    await load()
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) emit('expired')
    else formError.value = e instanceof Error ? e.message : String(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="card">
    <h2>奇观</h2>
    <div class="filters">
      <button
        v-for="f in FILTERS"
        :key="f.value"
        :class="{ secondary: filter !== f.value }"
        :disabled="busy"
        @click="choose(f.value)"
      >
        {{ f.label }}
      </button>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <table>
      <thead>
        <tr>
          <th>编号</th>
          <th>效果图</th>
          <th>作品</th>
          <th>岛 / 岛主</th>
          <th class="num">格数</th>
          <th class="num">举报</th>
          <th>状态</th>
          <th>时间</th>
          <th v-if="canAct">处置</th>
        </tr>
      </thead>
      <tbody>
        <template v-for="w in wonders" :key="w.id">
          <tr>
            <td>{{ w.id }}</td>
            <td>
              <span v-if="noImage.has(w.id)" class="muted">{{ previewError(w) }}</span>
              <a v-else :href="wonderPreviewUrl(w.id)" target="_blank" rel="noopener">
                <img
                  class="preview"
                  :src="wonderPreviewUrl(w.id)"
                  :alt="`奇观 #${w.id} 效果图`"
                  loading="lazy"
                  @error="noImage.add(w.id)"
                />
              </a>
            </td>
            <td class="text">
              <strong>{{ w.title }}</strong>
              <div>{{ w.description }}</div>
              <div v-if="w.model" class="muted">模型：{{ w.model }}</div>
            </td>
            <td>
              #{{ w.islandId }}
              <div><a :href="`#/members/${w.owner.id}`">{{ w.owner.nickname }}</a></div>
            </td>
            <td class="num">{{ w.cells }}</td>
            <td class="num" :class="{ neg: w.reports > 0 }">{{ w.reports }}</td>
            <td class="text">
              <span class="tag" :class="{ frozen: w.hiddenReason !== null }">{{ wonderStateLabel(w) }}</span>
              <div class="muted">{{ w.reviewed ? '已复核' : '未复核' }}</div>
              <div v-if="w.hiddenReason" class="muted">下架原因：{{ w.hiddenReason }}</div>
            </td>
            <td class="time">
              提交 {{ formatTime(w.createdAt) }}
              <div v-if="w.removedAt">拆除 {{ formatTime(w.removedAt) }}</div>
              <div v-if="w.purgeAfter">图片删除 {{ formatTime(w.purgeAfter) }}</div>
            </td>
            <td v-if="canAct">
              <div class="buttons">
                <button
                  v-if="canTakedown(w)"
                  class="danger"
                  :disabled="busy"
                  @click="open(w, 'takedown')"
                >
                  下架
                </button>
                <button
                  v-if="canRestore(w)"
                  class="secondary"
                  :disabled="busy"
                  @click="open(w, 'restore')"
                >
                  恢复
                </button>
              </div>
            </td>
          </tr>
          <tr v-if="canAct && target?.wonder.id === w.id">
            <td colspan="9">
              <form class="form" @submit.prevent="submit">
                <p class="muted">
                  {{
                    w.state === 'removed'
                      ? target.type === 'takedown'
                        ? '下架后岛史和回放里的标题不再公开。'
                        : '恢复后岛史和回放里的标题重新公开。'
                      : target.type === 'takedown'
                        ? '下架后图片和文字不再公开；奇观仍占着格子，由岛主自己拆除。'
                        : '恢复后重新公开，并算作已复核：之后的举报只计数，不再自动隐藏。'
                  }}
                </p>
                <label>
                  原因（必填，会永久记录）
                  <textarea v-model="reason" rows="2" maxlength="500" />
                </label>
                <p v-if="formError" class="error">{{ formError }}</p>
                <div class="buttons">
                  <button
                    :disabled="busy || !reason.trim()"
                    :class="{ danger: target.type === 'takedown' }"
                  >
                    {{ target.type === 'takedown' ? '确认下架' : '确认恢复' }}
                  </button>
                  <button type="button" class="secondary" :disabled="busy" @click="target = null">
                    取消
                  </button>
                </div>
              </form>
            </td>
          </tr>
        </template>
        <tr v-if="!wonders.length">
          <td :colspan="canAct ? 9 : 8" class="muted">{{ loading ? '加载中…' : '暂无奇观' }}</td>
        </tr>
      </tbody>
    </table>
    <button v-if="nextBefore" class="link" :disabled="loading" @click="load(nextBefore)">
      加载更早的记录
    </button>
  </div>
</template>

<style scoped>
.filters,
.buttons {
  display: flex;
  gap: 8px;
}
.filters {
  margin-bottom: 12px;
}
th {
  white-space: nowrap;
}
.preview {
  display: block;
  max-width: 160px;
  max-height: 160px;
  image-rendering: pixelated;
}
.text {
  max-width: 220px;
  overflow-wrap: anywhere;
}
.time {
  font-size: 12px;
  white-space: nowrap;
}
.buttons button {
  white-space: nowrap;
}
.form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-width: 480px;
}
label {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
</style>
