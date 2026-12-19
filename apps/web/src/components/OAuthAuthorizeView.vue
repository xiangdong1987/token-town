<script setup lang="ts">
// 远程 MCP 的浏览器授权页：AI 客户端把玩家带到这里，玩家选范围后允许或拒绝。
// 参数错误不跳转（防开放重定向）；只有服务器返回的 redirect 才会 location.assign。
import { onMounted, onUnmounted, ref } from 'vue'
import { ApiError, type GrantScope, api } from '../api'
import { t } from '../i18n'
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
      error.value = e instanceof ApiError ? e.message : t('auth.oauthNet')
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
    if (e instanceof ApiError && e.code === 'OAUTH_TOO_MANY') submitError.value = t('auth.oauthTooMany')
    else submitError.value = e instanceof ApiError ? e.message : t('auth.oauthNetDecide')
    busy.value = false
  }
}
</script>

<template>
  <main class="center">
    <div class="pixel-box card" data-testid="oauth-authorize">
      <h1>Token Town</h1>
      <p v-if="state === 'loading'" aria-live="polite">{{ t('auth.oauthLoading') }}</p>

      <template v-else-if="state === 'error'">
        <p class="error" role="alert" data-testid="oauth-error">{{ error }}</p>
        <p class="muted">{{ t('auth.oauthRetry') }}</p>
        <a class="btn ghost" href="/">{{ t('auth.home') }}</a>
      </template>

      <template v-else-if="state === 'guest'">
        <p>{{ t('auth.oauthGuest') }}</p>
        <template v-if="github">
          <a class="btn" :href="loginUrl" data-testid="oauth-login-github">{{ t('app.loginGithub') }}</a>
        </template>
        <p v-else class="muted" data-testid="oauth-login-hint">{{ t('auth.oauthGuestHint') }}</p>
      </template>

      <template v-else>
        <p class="lead">
          <strong class="name">{{ clientName }}</strong> {{ t('auth.oauthWants') }} <strong>{{ nickname }}</strong>{{ t('auth.oauthWantsPost') }}
        </p>
        <p class="muted">{{ t('auth.oauthClientNote', { host: redirectHost }) }}</p>
        <div class="field" role="radiogroup" :aria-label="t('auth.oauthScope')">
          <label class="radio"><input v-model="scope" type="radio" value="read" /> {{ t('agent.scopeReadDesc') }}</label>
          <label class="radio"><input v-model="scope" type="radio" value="propose" /> {{ t('agent.scopeProposeDesc') }}</label>
        </div>
        <p class="muted">{{ t('auth.oauthNote') }}</p>
        <p v-if="submitError" class="error" role="alert">{{ submitError }}</p>
        <div class="actions">
          <button class="btn" :disabled="busy" data-testid="oauth-allow" @click="decide('allow')">{{ t('auth.oauthAllow') }}</button>
          <button class="btn ghost" :disabled="busy" data-testid="oauth-deny" @click="decide('deny')">{{ t('auth.oauthDeny') }}</button>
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
