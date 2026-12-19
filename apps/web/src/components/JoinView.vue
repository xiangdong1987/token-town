<script setup lang="ts">
import { ref } from 'vue'
import { ApiError, api, newKey } from '../api'
import { type AuthNotice, githubStartUrl } from '../auth'
import { t } from '../i18n'

const props = defineProps<{
  code: string
  /** 本服是否启用 GitHub 登录。 */
  github: boolean
  /** 「用 GitHub 入驻」失败时带回的提示。 */
  flash: AuthNotice | null
}>()
const emit = defineEmits<{ joined: [islandId: number] }>()

const nickname = ref('')
const error = ref('')
const busy = ref(false)

/** 用 GitHub 入驻：整页跳到授权页，邀请码与昵称一起带上，回来时已入驻并绑定。 */
function joinWithGithub() {
  location.assign(githubStartUrl('join', { code: props.code, nickname: nickname.value }))
}

async function join() {
  busy.value = true
  error.value = ''
  try {
    await api.redeem(props.code, nickname.value)
    const settled = await api.settle(newKey())
    emit('joined', settled.islandId)
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('common.networkRetry')
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <main class="center">
    <form class="pixel-box card" @submit.prevent="join">
      <h1>Token Town</h1>
      <p>{{ t('auth.tagline') }}</p>
      <label>
        {{ t('auth.nickname') }}
        <input v-model="nickname" maxlength="16" required autofocus />
      </label>
      <div class="actions">
        <button class="btn" :disabled="busy || !nickname.trim() || !code">{{ t('auth.join') }}</button>
        <button
          v-if="github"
          type="button"
          class="btn ghost"
          :disabled="busy || !nickname.trim() || !code"
          data-testid="join-github"
          @click="joinWithGithub"
        >
          {{ t('auth.joinGithub') }}
        </button>
      </div>
      <p v-if="github" class="muted">{{ t('auth.joinGithubNote') }}</p>
      <p v-if="!code" class="error">{{ t('auth.missingCode') }}</p>
      <p v-if="error" class="error">{{ error }}</p>
      <p v-else-if="flash" :class="flash.ok ? 'notice' : 'error'" role="status">{{ flash.text }}</p>
    </form>
  </main>
</template>

<style scoped>
.actions { display: flex; flex-wrap: wrap; gap: 0 16px; }
</style>
