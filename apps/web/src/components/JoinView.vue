<script setup lang="ts">
import { ref } from 'vue'
import { ApiError, api, newKey } from '../api'

const props = defineProps<{ code: string }>()
const emit = defineEmits<{ joined: [islandId: number] }>()

const nickname = ref('')
const error = ref('')
const busy = ref(false)

async function join() {
  busy.value = true
  error.value = ''
  try {
    await api.redeem(props.code, nickname.value)
    const settled = await api.settle(newKey())
    emit('joined', settled.islandId)
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : '网络错误，请重试'
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <main class="center">
    <form class="pixel-box card" @submit.prevent="join">
      <h1>Token Town</h1>
      <p>每个人有一座自己的岛。取个昵称，入驻你的小岛。</p>
      <label>
        昵称（公开显示）
        <input v-model="nickname" maxlength="16" required autofocus />
      </label>
      <button class="btn" :disabled="busy || !nickname.trim() || !code">入驻</button>
      <p v-if="!code" class="error">缺少邀请码，请使用完整的邀请链接。</p>
      <p v-if="error" class="error">{{ error }}</p>
    </form>
  </main>
</template>
