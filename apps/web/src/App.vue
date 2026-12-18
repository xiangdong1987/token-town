<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ApiError, type Me, api, newKey } from './api'
import IslandView from './components/IslandView.vue'
import JoinView from './components/JoinView.vue'

// 极简路由：/join?code=…、/island/:id、/
const path = ref(location.pathname)
const inviteCode = new URLSearchParams(location.search).get('code') ?? ''
const me = ref<Me | null>(null)
const status = ref<'loading' | 'guest' | 'ready' | 'error'>('loading')
const error = ref('')

function go(to: string) {
  history.pushState(null, '', to)
  path.value = to
}
window.addEventListener('popstate', () => (path.value = location.pathname))

async function refreshMe() {
  try {
    me.value = await api.me()
    status.value = 'ready'
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) status.value = 'guest'
    else {
      status.value = 'error'
      error.value = e instanceof Error ? e.message : '加载失败'
    }
  }
}

async function settle() {
  const r = await api.settle(newKey())
  await refreshMe()
  go(`/island/${r.islandId}`)
}

async function joined(islandId: number) {
  await refreshMe()
  go(`/island/${islandId}`)
}

function islandFromPath(): number | null {
  const m = path.value.match(/^\/island\/(\d+)$/)
  return m ? Number(m[1]) : null
}

onMounted(refreshMe)
</script>

<template>
  <JoinView v-if="path === '/join'" :code="inviteCode" @joined="joined" />
  <main v-else-if="status === 'loading'" class="center"><p>加载中…</p></main>
  <main v-else-if="status === 'guest'" class="center">
    <div class="pixel-box card">
      <h1>Token Town</h1>
      <p>目前是邀请制试玩。请使用好友发给你的邀请链接进入。</p>
    </div>
  </main>
  <main v-else-if="status === 'error'" class="center">
    <div class="pixel-box card"><p class="error">{{ error }}</p></div>
  </main>
  <main v-else-if="me && !me.member" class="center">
    <div class="pixel-box card">
      <h1>欢迎，{{ me.player.nickname }}</h1>
      <button class="btn" @click="settle">入驻我的小岛</button>
    </div>
  </main>
  <IslandView
    v-else-if="me && me.member"
    :me="me"
    :island-id="islandFromPath() ?? me.member.islandId"
    @navigate="(id) => go(`/island/${id}`)"
    @refresh-me="refreshMe"
  />
</template>
