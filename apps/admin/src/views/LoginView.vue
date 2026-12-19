<script setup lang="ts">
import { ref } from 'vue'
import { ApiError, api, type AdminMe } from '../api'

const emit = defineEmits<{ 'logged-in': [AdminMe] }>()
const username = ref('')
const password = ref('')
const code = ref('')
const error = ref('')
const busy = ref(false)

async function submit() {
  error.value = ''
  busy.value = true
  try {
    emit('logged-in', await api.login(username.value, password.value, code.value))
  } catch (e) {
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
      <label>用户名<input v-model="username" autocomplete="username" required /></label>
      <label>
        密码<input v-model="password" type="password" autocomplete="current-password" required />
      </label>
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
</style>
