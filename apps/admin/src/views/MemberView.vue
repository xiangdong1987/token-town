<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  ApiError,
  actionLabel,
  adjustError,
  api,
  formatTime,
  newKey,
  reasonLabel,
  signed,
  type ActionRequest,
  type AdminAction,
  type LedgerEntry,
  type Member,
} from '../api'

const props = defineProps<{ id: number; canAct: boolean }>()
const emit = defineEmits<{ expired: [] }>()

const member = ref<Member | null>(null)
const entries = ref<LedgerEntry[]>([])
const nextBefore = ref<number | null>(null)
const actions = ref<AdminAction[]>([])
const error = ref('')

function fail(e: unknown) {
  if (e instanceof ApiError && e.status === 401) emit('expired')
  else error.value = e instanceof Error ? e.message : String(e)
}

async function load() {
  error.value = ''
  try {
    const [m, l, a] = await Promise.all([
      api.member(props.id),
      api.ledger(props.id),
      api.actions(props.id),
    ])
    member.value = m
    entries.value = l.entries
    nextBefore.value = l.nextBefore
    actions.value = a.actions
  } catch (e) {
    fail(e)
  }
}
watch(() => props.id, load, { immediate: true })

async function more() {
  if (!nextBefore.value) return
  try {
    const l = await api.ledger(props.id, nextBefore.value)
    entries.value.push(...l.entries)
    nextBefore.value = l.nextBefore
  } catch (e) {
    fail(e)
  }
}

// 处置表单。同一次填写用同一个幂等键，网络重试不会重复执行；提交成功后换新键。
const mode = ref<'adjust' | 'freeze' | null>(null)
const amount = ref('')
const reason = ref('')
const key = ref(newKey())
const busy = ref(false)
const formError = ref('')

const freezeType = computed(() => (member.value?.frozen ? 'unfreeze' : 'freeze'))
const adjustProblem = computed(() =>
  member.value ? adjustError(amount.value, reason.value, member.value.balance) : '加载中',
)

function open(m: 'adjust' | 'freeze') {
  mode.value = m
  amount.value = ''
  reason.value = ''
  formError.value = ''
  key.value = newKey()
}

async function submit() {
  if (!member.value || !mode.value) return
  let body: ActionRequest
  if (mode.value === 'adjust') {
    if (adjustProblem.value) return
    body = {
      type: 'adjust',
      playerId: member.value.id,
      amount: Number(amount.value.trim()),
      reason: reason.value.trim(),
    }
  } else {
    if (!reason.value.trim()) return
    body = { type: freezeType.value, playerId: member.value.id, reason: reason.value.trim() }
  }
  const verb =
    body.type === 'adjust'
      ? `给 ${member.value.nickname} ${body.amount > 0 ? '补发' : '扣回'} ${Math.abs(body.amount)} 币`
      : `${actionLabel(body.type)} ${member.value.nickname}`
  if (!confirm(`确认${verb}？\n原因：${body.reason}\n此操作会永久记录。`)) return
  busy.value = true
  formError.value = ''
  try {
    await api.act(body, key.value)
    mode.value = null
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
  <p><a href="#/members">← 玩家列表</a></p>
  <p v-if="error" class="error">{{ error }}</p>
  <template v-if="member">
    <div class="card">
      <h2>
        {{ member.nickname }}
        <span class="muted">#{{ member.id }}</span>
        <span v-if="member.frozen" class="tag frozen">已冻结</span>
      </h2>
      <div class="stats">
        <div class="stat">
          <div class="label">余额</div>
          <div class="value">{{ member.balance }}</div>
        </div>
        <div class="stat">
          <div class="label">买入 / 售出</div>
          <div class="value">{{ member.purchases }} / {{ member.sales }}</div>
        </div>
        <div class="stat">
          <div class="label">入驻时间</div>
          <div>{{ formatTime(member.joinedAt) }}</div>
        </div>
      </div>
      <p v-if="member.frozen" class="error">冻结原因：{{ member.frozenReason }}</p>
      <div v-if="canAct" class="actions">
        <button class="secondary" @click="open('adjust')">调整单</button>
        <button :class="member.frozen ? 'secondary' : 'danger'" @click="open('freeze')">
          {{ member.frozen ? '解冻' : '冻结' }}
        </button>
      </div>
      <form v-if="mode" class="form" @submit.prevent="submit">
        <template v-if="mode === 'adjust'">
          <label>
            金额（正数补发，负数扣回）
            <input v-model="amount" placeholder="例如 20 或 -15" />
          </label>
          <p class="muted">调整单作为新的账本行记录，不改旧行；扣回后余额不能为负。</p>
        </template>
        <p v-else class="muted">
          {{
            member.frozen
              ? '解冻后恢复建造、购买、每日领取。'
              : '冻结后不能建造、上架、购买、领取每日委托，别人也买不了 TA 的店；浏览和留言不受影响。'
          }}
        </p>
        <label>原因（必填，会永久记录）<textarea v-model="reason" rows="2" /></label>
        <p v-if="mode === 'adjust' && amount && adjustProblem" class="error">{{ adjustProblem }}</p>
        <p v-if="formError" class="error">{{ formError }}</p>
        <div class="actions">
          <button
            :disabled="busy || !reason.trim() || (mode === 'adjust' && !!adjustProblem)"
            :class="{ danger: mode === 'freeze' && !member.frozen }"
          >
            {{ mode === 'adjust' ? '提交调整单' : member.frozen ? '确认解冻' : '确认冻结' }}
          </button>
          <button type="button" class="secondary" @click="mode = null">取消</button>
        </div>
      </form>
    </div>

    <div class="card">
      <h2>账本流水</h2>
      <table>
        <thead>
          <tr>
            <th>时间</th>
            <th>原因</th>
            <th class="num">变动</th>
            <th class="num">变动后余额</th>
            <th>来源</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="e in entries" :key="e.id">
            <td>{{ formatTime(e.createdAt) }}</td>
            <td>{{ reasonLabel(e.reason) }}</td>
            <td class="num" :class="e.delta > 0 ? 'pos' : 'neg'">{{ signed(e.delta) }}</td>
            <td class="num">{{ e.balanceAfter }}</td>
            <td class="muted">
              {{ e.adminActionId ? `处置 #${e.adminActionId}` : `命令 #${e.commandId}` }}
            </td>
          </tr>
        </tbody>
      </table>
      <button v-if="nextBefore" class="link" @click="more">加载更早的记录</button>
    </div>

    <div class="card">
      <h2>处置记录</h2>
      <table>
        <tbody>
          <tr v-for="a in actions" :key="a.id">
            <td>{{ formatTime(a.createdAt) }}</td>
            <td>{{ actionLabel(a.action) }}</td>
            <td class="num">
              {{ a.action === 'adjust' ? signed(Number(a.payload.amount)) : '' }}
            </td>
            <td>{{ a.reason }}</td>
            <td class="muted">{{ a.admin }}</td>
          </tr>
          <tr v-if="!actions.length">
            <td class="muted">暂无</td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
</template>

<style scoped>
.actions {
  display: flex;
  gap: 8px;
  margin-top: 12px;
}
.form {
  margin-top: 16px;
  padding-top: 16px;
  border-top: 1px solid #e5e7eb;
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
