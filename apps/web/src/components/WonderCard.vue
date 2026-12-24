<script setup lang="ts">
// 点中奇观时的信息牌：标题、简介、岛主与 AI 自报（纯文本），按身份给拆除或举报按钮。
import { computed, ref } from 'vue'
import type { Wonder } from '../api'
import { wonderCardActions } from '../wonders'
import { t } from '../i18n'

const props = defineProps<{
  wonder: Wonder
  ownerName: string
  isOwner: boolean
  loggedIn: boolean
  replaying: boolean
  /** 拆除或举报请求进行中。 */
  busy?: boolean
  /** 这张牌开着期间已经举报成功。 */
  reported?: boolean
}>()
defineEmits<{ close: []; remove: []; report: [] }>()

const actions = computed(() => wonderCardActions(props.wonder, props))
/**
 * 拆除要点两次。牌子底边固定、向上长高，所以确认时把「取消」放在最后一行，
 * 正好接住原来「拆除」的位置：连点两下只会取消，不会拆掉。
 */
const confirming = ref(false)
</script>

<template>
  <div class="pixel-box info-card" data-testid="wonder-info">
    <button class="close" :aria-label="t('island.closePanel')" @click="$emit('close')">×</button>
    <b v-if="wonder.state === 'hidden'">{{ t('wonders.hidden') }}</b>
    <b v-else-if="wonder.state === 'removed'">{{ t('wonders.removed') }}</b>
    <template v-else>
      <b>{{ wonder.title }}</b>
      <span v-if="wonder.description" class="line">{{ wonder.description }}</span>
      <span class="line muted">{{ t('island.islandOf', { name: ownerName }) }}</span>
      <span v-if="wonder.model" class="line muted">{{ t('wonders.model', { model: wonder.model }) }}</span>
    </template>
    <span v-if="wonder.state === 'hidden' && isOwner && wonder.hiddenReason" class="line muted">
      {{ t('wonders.hiddenReason', { reason: wonder.hiddenReason }) }}
    </span>
    <div v-if="actions.includes('remove')" class="actions" :class="{ confirming }">
      <button v-if="!confirming" class="btn ghost" data-testid="wonder-remove" @click="confirming = true">{{ t('wonders.remove') }}</button>
      <template v-else>
        <button class="btn" :disabled="busy" data-testid="wonder-remove-confirm" @click="$emit('remove')">{{ t('wonders.removeConfirm') }}</button>
        <span class="warn">{{ t('wonders.removeWarning') }}</span>
        <button class="btn ghost" :disabled="busy" data-testid="wonder-remove-cancel" @click="confirming = false">{{ t('island.cancel') }}</button>
      </template>
    </div>
    <div v-if="actions.includes('report')" class="actions">
      <button class="btn ghost" :disabled="busy || reported" data-testid="wonder-report" @click="$emit('report')">
        {{ reported ? t('wonders.reported') : t('wonders.report') }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.info-card { position: absolute; z-index: 1; left: 20px; bottom: 150px; padding: 8px 36px 8px 12px; font-size: 12px; line-height: 1.5; max-width: 300px; overflow-wrap: anywhere; animation: pop-in .14s ease-out; }
.line { display: block; margin-top: 2px; font-size: 11px; }
.actions { display: flex; align-items: center; gap: 12px; margin: 8px 3px 3px; }
.actions .btn { flex: none; }
.actions.confirming { flex-direction: column; align-items: flex-start; }
.warn { font-size: 11px; }
.close { right: 6px; top: 6px; width: 24px; height: 24px; font-size: 20px; }
@media (max-width: 860px) {
  .info-card { left: 12px; right: 12px; bottom: 140px; max-width: none; }
}
</style>
