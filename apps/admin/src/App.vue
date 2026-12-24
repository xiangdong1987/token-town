<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { ApiError, api, type AdminMe } from './api'
import LoginView from './views/LoginView.vue'
import OverviewView from './views/OverviewView.vue'
import MembersView from './views/MembersView.vue'
import MemberView from './views/MemberView.vue'
import ActionsView from './views/ActionsView.vue'
import WondersView from './views/WondersView.vue'

const me = ref<AdminMe | null>(null)
const checking = ref(true)
const hash = ref(location.hash)

// 简单的 hash 路由：#/overview、#/members、#/members/12、#/wonders、#/actions
const route = computed(() => {
  const m = hash.value.match(/^#\/members\/(\d+)/)
  if (m) return { name: 'member' as const, id: Number(m[1]) }
  if (hash.value.startsWith('#/members')) return { name: 'members' as const }
  if (hash.value.startsWith('#/wonders')) return { name: 'wonders' as const }
  if (hash.value.startsWith('#/actions')) return { name: 'actions' as const }
  return { name: 'overview' as const }
})

function onHash() {
  hash.value = location.hash
}

onMounted(async () => {
  window.addEventListener('hashchange', onHash)
  try {
    me.value = await api.me()
  } catch (e) {
    if (!(e instanceof ApiError && e.status === 401)) console.error(e)
  } finally {
    checking.value = false
  }
})
onUnmounted(() => window.removeEventListener('hashchange', onHash))

async function logout() {
  await api.logout().catch(() => undefined)
  me.value = null
}

/** 子页面遇到 401（会话过期）时回到登录页。 */
function expired() {
  me.value = null
}
</script>

<template>
  <div v-if="checking" class="center muted">加载中…</div>
  <LoginView v-else-if="!me" @logged-in="me = $event" />
  <div v-else class="shell">
    <header>
      <strong>Token Town 运营后台</strong>
      <nav>
        <a href="#/overview" :class="{ on: route.name === 'overview' }">总览</a>
        <a href="#/members" :class="{ on: route.name === 'members' || route.name === 'member' }">玩家</a>
        <a href="#/wonders" :class="{ on: route.name === 'wonders' }">奇观</a>
        <a href="#/actions" :class="{ on: route.name === 'actions' }">处置记录</a>
      </nav>
      <span class="muted">{{ me.username }}（{{ me.role === 'operator' ? '处置' : '只读' }}）</span>
      <button class="link" @click="logout">退出</button>
    </header>
    <main>
      <OverviewView v-if="route.name === 'overview'" @expired="expired" />
      <MembersView v-else-if="route.name === 'members'" @expired="expired" />
      <MemberView
        v-else-if="route.name === 'member'"
        :id="route.id"
        :can-act="me.role === 'operator'"
        @expired="expired"
      />
      <WondersView
        v-else-if="route.name === 'wonders'"
        :can-act="me.role === 'operator'"
        @expired="expired"
      />
      <ActionsView v-else @expired="expired" />
    </main>
  </div>
</template>

<style>
:root {
  font-family: system-ui, -apple-system, 'PingFang SC', 'Microsoft YaHei', sans-serif;
  color: #1f2328;
  background: #f6f7f9;
  font-size: 14px;
}
body {
  margin: 0;
}
.center {
  display: grid;
  place-items: center;
  min-height: 100vh;
}
.muted {
  color: #6b7280;
}
.shell header {
  display: flex;
  align-items: center;
  gap: 24px;
  padding: 12px 24px;
  background: #fff;
  border-bottom: 1px solid #e5e7eb;
}
.shell nav {
  display: flex;
  gap: 16px;
  flex: 1;
}
.shell nav a {
  color: #374151;
  text-decoration: none;
  padding: 4px 0;
}
.shell nav a.on {
  color: #111827;
  font-weight: 600;
  border-bottom: 2px solid #2563eb;
}
main {
  max-width: 1100px;
  margin: 24px auto;
  padding: 0 24px;
}
.card {
  background: #fff;
  border: 1px solid #e5e7eb;
  border-radius: 8px;
  padding: 16px 20px;
  margin-bottom: 16px;
}
h2 {
  font-size: 16px;
  margin: 0 0 12px;
}
table {
  width: 100%;
  border-collapse: collapse;
}
th,
td {
  text-align: left;
  padding: 6px 8px;
  border-bottom: 1px solid #f0f1f3;
  vertical-align: top;
}
th {
  color: #6b7280;
  font-weight: 500;
}
td.num,
th.num {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.pos {
  color: #15803d;
}
.neg {
  color: #b91c1c;
}
.tag {
  display: inline-block;
  padding: 0 6px;
  border-radius: 4px;
  font-size: 12px;
  background: #eef2ff;
  color: #3730a3;
}
.tag.frozen {
  background: #fee2e2;
  color: #991b1b;
}
.error {
  color: #b91c1c;
}
input,
textarea,
select {
  font: inherit;
  padding: 6px 8px;
  border: 1px solid #d1d5db;
  border-radius: 6px;
}
button {
  font: inherit;
  padding: 6px 14px;
  border-radius: 6px;
  border: 1px solid #2563eb;
  background: #2563eb;
  color: #fff;
  cursor: pointer;
}
button:disabled {
  opacity: 0.5;
  cursor: default;
}
button.secondary {
  background: #fff;
  color: #2563eb;
}
button.danger {
  background: #b91c1c;
  border-color: #b91c1c;
}
button.link {
  background: none;
  border: none;
  color: #2563eb;
  padding: 0;
}
.stats {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  gap: 16px;
}
.stat .value {
  font-size: 24px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.stat .label {
  color: #6b7280;
  margin-bottom: 4px;
}
</style>
