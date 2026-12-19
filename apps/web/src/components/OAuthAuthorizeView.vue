<script setup lang="ts">
// 远程 MCP 的浏览器授权页：AI 客户端把玩家带到这里，玩家选范围后允许或拒绝。
// 参数错误不跳转（防开放重定向）；只有服务器返回的 redirect 才会 location.assign。
import { onMounted, onUnmounted, ref } from 'vue'
import { ApiError, type GrantScope, api } from '../api'
import { authorizeParams, authorizeQuery, githubReturnTo } from '../oauth'

type State = 'loading' | 'error' | 'guest' | 'consent'
const state = ref<State>('loading')
const error = ref('')
const github = ref(false)
const clientName = ref('')
const redirectHost = ref('')
const nickname = ref('')
const scope = ref<GrantScope>('propose')
const busy = ref(false)
const submitError = ref('')

const query = authorizeQuery(location.search)
const params = authorizeParams(location.search)
const loginUrl = githubReturnTo(location.pathname, location.search ? `?${query}` : '')

// 授权页不向外发 Referer
const meta = document.createElement('meta')
meta.name = 'referrer'
meta.content = 'no-referrer'
document.head.appendChild(meta)
onUnmounted(() => meta.remove())

onMounted(async () => {
  try {
    const info = await api.oauthAuthorize(query)
    if ('redirect' in info) {
      location.assign(info.redirect)
      return
    }
    clientName.value = info.clientName
    redirectHost.value = info.redirectHost
    nickname.value = info.nickname
    scope.value = info.defaultScope
    state.value = 'consent'
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) {
      try {
        github.value = (await api.providers()).github === true
      } catch {
        github.value = false
      }
      state.value = 'guest'
    } else {
      error.value = e instanceof ApiError ? e.message : '网络错误，没能读取授权请求。'
      state.value = 'error'
    }
  }
})

async function decide(decision: 'allow' | 'deny') {
  if (busy.value) return
  busy.value = true
  submitError.value = ''
  try {
    const r = await api.oauthDecide(params, scope.value, decision)
    location.assign(r.redirect)
  } catch (e) {
    if (e instanceof ApiError && e.code === 'OAUTH_TOO_MANY') submitError.value = '授权连接太多，先在『连接 AI』里撤销一些'
    else submitError.value = e instanceof ApiError ? e.message : '网络中断，请重试'
    busy.value = false
  }
}
</script>

<template>
  <main class="center">
    <div class="pixel-box card" data-testid="oauth-authorize">
      <h1>Token Town</h1>
      <p v-if="state === 'loading'" aria-live="polite">正在读取授权请求…</p>

      <template v-else-if="state === 'error'">
        <p class="error" role="alert" data-testid="oauth-error">{{ error }}</p>
        <p class="muted">请回到 AI 客户端重新发起连接。</p>
        <a class="btn ghost" href="/">回首页</a>
      </template>

      <template v-else-if="state === 'guest'">
        <p>先进入你的岛，再回来授权。</p>
        <template v-if="github">
          <a class="btn" :href="loginUrl" data-testid="oauth-login-github">用 GitHub 登录</a>
        </template>
        <p v-else class="muted" data-testid="oauth-login-hint">请用你平时玩的浏览器打开这个页面，或找运营要登录链接。</p>
      </template>

      <template v-else>
        <p class="lead">
          <strong class="name">{{ clientName }}</strong> 想连接 <strong>{{ nickname }}</strong> 的岛
        </p>
        <p class="muted">名字由客户端自报。授权后会回到：{{ redirectHost }}</p>
        <div class="field" role="radiogroup" aria-label="授权范围">
          <label class="radio"><input v-model="scope" type="radio" value="read" /> 只读：AI 只能查看</label>
          <label class="radio"><input v-model="scope" type="radio" value="propose" /> 读取＋提案：AI 还能提交方案（仍要你确认）</label>
        </div>
        <p class="muted">AI 提出的每个方案都要你在网页上确认才会执行。连接有效 30 天，可随时在『连接 AI』里撤销。</p>
        <p v-if="submitError" class="error" role="alert">{{ submitError }}</p>
        <div class="actions">
          <button class="btn" :disabled="busy" data-testid="oauth-allow" @click="decide('allow')">允许</button>
          <button class="btn ghost" :disabled="busy" data-testid="oauth-deny" @click="decide('deny')">拒绝</button>
        </div>
      </template>
    </div>
  </main>
</template>

<style scoped>
.lead { margin: 4px 0; font-size: 15px; }
.name { overflow-wrap: anywhere; }
.muted { overflow-wrap: anywhere; }
.radio { display: flex; gap: 6px; align-items: baseline; margin: 6px 0; }
.radio input { width: auto; margin: 0; box-shadow: none; }
.actions { display: flex; gap: 12px; flex-wrap: wrap; }
</style>
