<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ApiError, GITHUB_LOGIN_URL, api, authNotice, type AdminMe } from '../api'

const emit = defineEmits<{ 'logged-in': [AdminMe] }>()
const username = ref('')
const password = ref('')
const code = ref('')
const error = ref('')
const busy = ref(false)
const github = ref(false)
/** GitHub 已授权，只差验证码。 */
const githubStep = ref(false)

onMounted(() => {
  // 读取 GitHub 回调带回的结果码，然后从地址栏去掉，刷新时不再重复提示。
  const params = new URLSearchParams(location.search)
  const auth = params.get('auth')
  if (auth !== null) {
    params.delete('auth')
    const rest = params.toString()
    history.replaceState(null, '', location.pathname + (rest ? `?${rest}` : '') + location.hash)
  }
  githubStep.value = auth === 'github_totp'
  error.value = authNotice(auth) ?? ''
  api
    .loginMethods()
    .then((m) => (github.value = m.github))
    .catch(() => undefined)
})

function usePassword() {
  githubStep.value = false
  code.value = ''
  error.value = ''
}

async function submit() {
  error.value = ''
  busy.value = true
  try {
    const me = githubStep.value
      ? await api.loginGithub(code.value)
      : await api.login(username.value, password.value, code.value)
    emit('logged-in', me)
  } catch (e) {
    if (e instanceof ApiError && e.code === 'ADMIN_GITHUB_TICKET_INVALID') githubStep.value = false
    error.value = e instanceof ApiError ? e.message : '登录失败，请稍后再试'
    code.value = ''
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="center">
    <form class="card login" @submit.prevent="submit">
      <h2>Token Town 运营后台</h2>
      <p v-if="githubStep" class="muted">GitHub 已授权，再填一下验证码。</p>
      <template v-else>
        <label>用户名<input v-model="username" autocomplete="username" required /></label>
        <label>
          密码<input v-model="password" type="password" autocomplete="current-password" required />
        </label>
      </template>
      <label>
        验证码
        <input
          v-model="code"
          inputmode="numeric"
          autocomplete="one-time-code"
          pattern="\d{6}"
          maxlength="6"
          placeholder="验证器 App 里的 6 位数字"
          required
        />
      </label>
      <p v-if="error" class="error">{{ error }}</p>
      <button :disabled="busy">登录</button>
      <button v-if="githubStep" type="button" class="link" @click="usePassword">改用密码登录</button>
      <a v-else-if="github" class="github" :href="GITHUB_LOGIN_URL">用 GitHub 登录</a>
    </form>
  </div>
</template>

<style scoped>
.login {
  width: 320px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  color: #374151;
}
.github {
  text-align: center;
  color: #374151;
}
</style>
