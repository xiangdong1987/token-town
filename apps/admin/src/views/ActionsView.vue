<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ApiError, actionLabel, api, formatTime, signed, type AdminAction } from '../api'

const emit = defineEmits<{ expired: [] }>()
const actions = ref<AdminAction[]>([])
const nextBefore = ref<number | null>(null)
const error = ref('')

async function load(before?: number) {
  error.value = ''
  try {
    const r = await api.actions(undefined, before)
    actions.value = before ? [...actions.value, ...r.actions] : r.actions
    nextBefore.value = r.nextBefore
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) emit('expired')
    else error.value = e instanceof Error ? e.message : String(e)
  }
}
onMounted(() => load())
</script>

<template>
  <div class="card">
    <h2>处置记录</h2>
    <p class="muted">只追加，不能修改或删除。</p>
    <p v-if="error" class="error">{{ error }}</p>
    <table>
      <thead>
        <tr>
          <th>编号</th>
          <th>时间</th>
          <th>操作人</th>
          <th>动作</th>
          <th>玩家</th>
          <th class="num">金额</th>
          <th>原因</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="a in actions" :key="a.id">
          <td>{{ a.id }}</td>
          <td>{{ formatTime(a.createdAt) }}</td>
          <td>{{ a.admin }}</td>
          <td>{{ actionLabel(a.action) }}</td>
          <td>
            <a v-if="a.playerId" :href="`#/members/${a.playerId}`">{{ a.nickname }}</a>
          </td>
          <td class="num">{{ a.action === 'adjust' ? signed(Number(a.payload.amount)) : '' }}</td>
          <td>{{ a.reason }}</td>
        </tr>
        <tr v-if="!actions.length">
          <td colspan="7" class="muted">暂无处置</td>
        </tr>
      </tbody>
    </table>
    <button v-if="nextBefore" class="link" @click="load(nextBefore)">加载更早的记录</button>
  </div>
</template>
