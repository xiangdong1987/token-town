<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ApiError, type Me, api, newKey } from './api'
import { authNotice, githubStartUrl, takeParam } from './auth'
import IslandView from './components/IslandView.vue'
import JoinView from './components/JoinView.vue'
import LoginLinkView from './components/LoginLinkView.vue'
import LocaleSwitch from './components/LocaleSwitch.vue'
import OAuthAuthorizeView from './components/OAuthAuthorizeView.vue'
import { t } from './i18n'

// 极简路由：/join?code=…、/island/:id、/login?token=…、/
const path = ref(location.pathname)
const inviteCode = new URLSearchParams(location.search).get('code') ?? ''
// GitHub 回调带回的结果码：读出后立即从地址栏移除
const authCode = takeParam('auth')
const flash = authCode ? authNotice(authCode) : null
const me = ref<Me | null>(null)
const status = ref<'loading' | 'guest' | 'ready' | 'error'>('loading')
const error = ref('')
/** 本服是否启用 GitHub 登录；查询失败按未启用处理（不显示任何 GitHub 入口）。 */
const github = ref(false)
const githubLogin = githubStartUrl('login')

function go(to: string, replace = false) {
  if (replace) history.replaceState(null, '', to)
  else history.pushState(null, '', to)
  path.value = to
}
window.addEventListener('popstate', () => (path.value = location.pathname))

// 只采用最后一次 /me 的结果，防止旧的 401 盖掉刚登录的状态
let meSeq = 0
async function refreshMe() {
  const seq = ++meSeq
  try {
    const next = await api.me()
    if (seq !== meSeq) return
    me.value = next
    status.value = 'ready'
  } catch (e) {
    if (seq !== meSeq) return
    if (e instanceof ApiError && e.status === 401) status.value = 'guest'
    else {
      status.value = 'error'
      error.value = e instanceof Error ? e.message : t('common.loadFailed')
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

/** 登录链接兑换成功：进自己的岛（还没入驻就回首页）。 */
async function loggedIn(next: Me) {
  me.value = next
  await refreshMe()
  go(next.member ? `/island/${next.member.islandId}` : '/', true)
}

async function loadProviders() {
  try {
    github.value = (await api.providers()).github === true
  } catch {
    github.value = false
  }
}

function islandFromPath(): number | null {
  const m = path.value.match(/^\/island\/(\d+)$/)
  return m ? Number(m[1]) : null
}

onMounted(() => {
  void loadProviders()
  // 登录链接页与授权页自己处理登录状态，不走游戏启动流程（免得丢掉查询串）
  if (path.value !== '/login' && path.value !== '/oauth/authorize') void refreshMe()
})
</script>

<template>
  <LoginLinkView v-if="path === '/login'" @done="loggedIn" />
  <OAuthAuthorizeView v-else-if="path === '/oauth/authorize'" />
  <JoinView v-else-if="path === '/join'" :code="inviteCode" :github="github" :flash="flash" @joined="joined" />
  <main v-else-if="status === 'loading'" class="center"><p>{{ t('common.loading') }}</p></main>
  <main v-else-if="status === 'guest'" class="center">
    <div class="pixel-box card">
      <h1>Token Town</h1>
      <p>{{ t('app.inviteOnly') }}</p>
      <p v-if="flash" :class="flash.ok ? 'notice' : 'error'" role="status">{{ flash.text }}</p>
      <template v-if="github">
        <p class="muted">{{ t('app.githubBoundHint') }}</p>
        <a class="btn" :href="githubLogin" data-testid="login-github">{{ t('app.loginGithub') }}</a>
      </template>
    </div>
  </main>
  <main v-else-if="status === 'error'" class="center">
    <div class="pixel-box card"><p class="error">{{ error }}</p></div>
  </main>
  <main v-else-if="me && !me.member" class="center">
    <div class="pixel-box card">
      <h1>{{ t('app.welcome', { name: me.player.nickname }) }}</h1>
      <p v-if="flash" :class="flash.ok ? 'notice' : 'error'" role="status">{{ flash.text }}</p>
      <button class="btn" @click="settle">{{ t('app.settle') }}</button>
    </div>
  </main>
  <IslandView
    v-else-if="me && me.member"
    :me="me"
    :island-id="islandFromPath() ?? me.member.islandId"
    :github="github"
    :flash="flash"
    @navigate="(id) => go(`/island/${id}`)"
    @refresh-me="refreshMe"
  />
  <LocaleSwitch v-if="!(me && me.member) || path === '/login' || path === '/join'" class="page-locale" />
</template>

<style scoped>
.page-locale { position: fixed; right: 16px; bottom: 16px; z-index: 2; }
</style>
