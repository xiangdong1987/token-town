<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { ApiError, type Me, api } from '../api'
import { authMessage, redeemFromAddress } from '../auth'
import { t } from '../i18n'

const emit = defineEmits<{ done: [me: Me] }>()

const error = ref('')

// 令牌在组件建立时就从地址栏抹掉（早于任何请求）
const pending = redeemFromAddress(api.redeemLoginLink)

// 只在登录链接页生效：离开本页的请求不带 Referer（令牌虽已抹掉，仍保险起见）
const meta = document.createElement('meta')
meta.name = 'referrer'
meta.content = 'no-referrer'
document.head.appendChild(meta)
onUnmounted(() => meta.remove())

onMounted(async () => {
  if (!pending) {
    error.value = t('auth.missingToken')
    return
  }
  try {
    emit('done', await pending)
  } catch (e) {
    if (e instanceof ApiError && e.code === 'LOGIN_LINK_INVALID') error.value = authMessage(e.code)
    else if (e instanceof ApiError) error.value = e.message
    else error.value = t('auth.netLogin')
  }
})
</script>

<template>
  <main class="center">
    <div class="pixel-box card" data-testid="login-link">
      <h1>Token Town</h1>
      <p v-if="!error" aria-live="polite">{{ t('auth.signingIn') }}</p>
      <template v-else>
        <p class="error" role="alert">{{ error }}</p>
        <p>{{ t('auth.linkOnce') }}</p>
        <a class="btn ghost" href="/">{{ t('auth.home') }}</a>
      </template>
    </div>
  </main>
</template>
