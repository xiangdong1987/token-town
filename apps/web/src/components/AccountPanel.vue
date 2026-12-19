<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { ApiError, type Me, api } from '../api'
import { githubStartUrl } from '../auth'
import { t } from '../i18n'
import LocaleSwitch from './LocaleSwitch.vue'

defineProps<{ me: Me; github: boolean }>()
const emit = defineEmits<{ close: [] }>()

const busy = ref(false)
const error = ref('')
const bindUrl = githubStartUrl('bind')

async function logout() {
  busy.value = true
  error.value = ''
  try {
    await api.logout()
    // 整页回首页，清掉所有内存里的状态
    location.assign('/')
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('common.networkRetry')
    busy.value = false
  }
}

function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}
onMounted(() => window.addEventListener('keydown', onKey))
onBeforeUnmount(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <div class="scrim" @click.self="emit('close')">
    <div class="pixel-box dialog" role="dialog" aria-modal="true" aria-labelledby="account-title" data-testid="account-panel">
      <button class="close" :aria-label="t('account.close')" @click="emit('close')">×</button>
      <h3 id="account-title">{{ t('account.title') }}</h3>

      <dl class="rows">
        <dt>{{ t('account.nickname') }}</dt>
        <dd class="nick">{{ me.player.nickname }}</dd>
        <template v-if="github">
          <dt>GitHub</dt>
          <dd v-if="me.github" data-testid="github-login">{{ t('account.bound') }} <b>@{{ me.github.login }}</b></dd>
          <dd v-else>{{ t('account.unbound') }}</dd>
        </template>
        <dt>{{ t('common.language') }}</dt>
        <dd><LocaleSwitch /></dd>
      </dl>

      <section v-if="github" class="block">
        <p v-if="me.github" class="muted">{{ t('account.boundHint') }}</p>
        <template v-else>
          <p class="muted">{{ t('account.bindHint') }}</p>
          <a class="btn" :href="bindUrl" data-testid="bind-github">{{ t('account.bind') }}</a>
        </template>
      </section>
      <p v-else class="muted block">{{ t('account.noGithubHint') }}</p>

      <section class="block">
        <button class="btn ghost" :disabled="busy" data-testid="logout" @click="logout">{{ t('account.logout') }}</button>
        <p v-if="error" class="error">{{ error }}</p>
      </section>
    </div>
  </div>
</template>

<style scoped>
.scrim { position: fixed; inset: 0; z-index: 10; display: grid; place-items: center; padding: 20px; background: rgb(20 12 6 / 45%); }
.dialog {
  position: relative; width: 100%; max-width: 360px; max-height: calc(100vh - 40px); overflow-y: auto; overscroll-behavior: contain;
  padding: 16px 18px; font-size: 12px; line-height: 1.6;
}
.dialog h3 { font-size: 24px; color: var(--btn); margin-right: 40px; }
.close { position: absolute; right: 8px; top: 6px; background: none; color: var(--ink); font-size: 24px; line-height: 1; padding: 2px 6px; }
.rows { display: grid; grid-template-columns: auto 1fr; gap: 6px 12px; margin: 0; }
.rows dt { opacity: .7; }
.rows dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
.block { border-top: 3px dashed var(--slot-line); margin-top: 12px; padding-top: 4px; }
.block .btn { margin-top: 4px; }
</style>
