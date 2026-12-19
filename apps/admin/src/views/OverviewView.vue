<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ApiError, api, reasonLabel, signed, type Overview } from '../api'

const emit = defineEmits<{ expired: [] }>()
const days = ref(14)
const data = ref<Overview | null>(null)
const error = ref('')

async function load() {
  error.value = ''
  try {
    data.value = await api.overview(days.value)
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) emit('expired')
    else error.value = e instanceof Error ? e.message : String(e)
  }
}
onMounted(load)
watch(days, load)

const totals = computed(() => {
  const d = data.value?.daily ?? []
  return {
    issued: d.reduce((s, x) => s + x.issued, 0),
    sunk: d.reduce((s, x) => s + x.sunk, 0),
    trades: d.reduce((s, x) => s + x.trades, 0),
    volume: d.reduce((s, x) => s + x.tradeVolume, 0),
  }
})
const reasons = computed(() => {
  const set = new Set<string>()
  for (const d of data.value?.daily ?? []) Object.keys(d.byReason).forEach((r) => set.add(r))
  return [...set].sort()
})
// 新的一天在上
const rows = computed(() => [...(data.value?.daily ?? [])].reverse())
</script>

<template>
  <p v-if="error" class="error">{{ error }}</p>
  <template v-if="data">
    <div class="card stats">
      <div class="stat">
        <div class="label">世界总币量</div>
        <div class="value">{{ data.totalCoins }}</div>
        <div v-if="data.reconciled" class="muted">与账本合计一致</div>
        <div v-else class="error">账本合计 {{ data.ledgerTotal }}，对不上</div>
      </div>
      <div class="stat">
        <div class="label">成员</div>
        <div class="value">{{ data.members }}</div>
        <div class="muted">冻结 {{ data.frozenMembers }}</div>
      </div>
      <div class="stat">
        <div class="label">近 {{ data.days }} 天发币 / 回收</div>
        <div class="value">
          <span class="pos">{{ totals.issued }}</span> / <span class="neg">{{ totals.sunk }}</span>
        </div>
        <div class="muted">净增 {{ signed(totals.issued - totals.sunk) }}</div>
      </div>
      <div class="stat">
        <div class="label">近 {{ data.days }} 天成交</div>
        <div class="value">{{ totals.trades }} 笔</div>
        <div class="muted">
          金额 {{ totals.volume }}，均价
          {{ totals.trades ? (totals.volume / totals.trades).toFixed(1) : '—' }}
        </div>
      </div>
    </div>
    <div class="card">
      <h2>
        每日流向（UTC 日）
        <select v-model.number="days">
          <option :value="7">近 7 天</option>
          <option :value="14">近 14 天</option>
          <option :value="30">近 30 天</option>
          <option :value="90">近 90 天</option>
        </select>
      </h2>
      <table>
        <thead>
          <tr>
            <th>日期</th>
            <th class="num">发币</th>
            <th class="num">回收</th>
            <th class="num">成交笔数</th>
            <th class="num">成交金额</th>
            <th v-for="r in reasons" :key="r" class="num">{{ reasonLabel(r) }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="d in rows" :key="d.day">
            <td>{{ d.day }}</td>
            <td class="num pos">{{ d.issued || '' }}</td>
            <td class="num neg">{{ d.sunk || '' }}</td>
            <td class="num">{{ d.trades || '' }}</td>
            <td class="num">{{ d.tradeVolume || '' }}</td>
            <td v-for="r in reasons" :key="r" class="num">
              {{ d.byReason[r] !== undefined ? signed(d.byReason[r]) : '' }}
            </td>
          </tr>
        </tbody>
      </table>
      <p class="muted">
        发币 = 除「售出」外的入账，回收 = 除「购买」外的出账；玩家之间的买卖只是转手，不计入发币和回收。
      </p>
    </div>
  </template>
</template>
