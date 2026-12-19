<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ApiError, api, formatTime, type Member } from '../api'

const emit = defineEmits<{ expired: [] }>()
const q = ref('')
const members = ref<Member[]>([])
const error = ref('')

async function search() {
  error.value = ''
  try {
    members.value = (await api.members(q.value)).members
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) emit('expired')
    else error.value = e instanceof Error ? e.message : String(e)
  }
}
onMounted(search)
</script>

<template>
  <div class="card">
    <form class="search" @submit.prevent="search">
      <input v-model="q" placeholder="昵称或玩家编号" />
      <button>搜索</button>
    </form>
    <p v-if="error" class="error">{{ error }}</p>
    <table>
      <thead>
        <tr>
          <th>编号</th>
          <th>昵称</th>
          <th class="num">余额</th>
          <th>状态</th>
          <th>入驻时间</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="m in members" :key="m.id">
          <td>{{ m.id }}</td>
          <td><a :href="`#/members/${m.id}`">{{ m.nickname }}</a></td>
          <td class="num">{{ m.balance }}</td>
          <td><span v-if="m.frozen" class="tag frozen">已冻结</span></td>
          <td>{{ formatTime(m.joinedAt) }}</td>
        </tr>
        <tr v-if="!members.length">
          <td colspan="5" class="muted">没有找到玩家</td>
        </tr>
      </tbody>
    </table>
    <p class="muted">最多显示 50 位，最新入驻的在前。</p>
  </div>
</template>

<style scoped>
.search {
  display: flex;
  gap: 8px;
  margin-bottom: 12px;
}
.search input {
  flex: 1;
  max-width: 320px;
}
</style>
