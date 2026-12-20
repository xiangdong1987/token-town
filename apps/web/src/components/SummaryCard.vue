<script setup lang="ts">
// 离线摘要：自己不在时别人在自己岛上做了什么，以及没看过的贡献奖励。关闭即标记已读。
import { computed } from 'vue'
import type { Summary } from '../api'
import { describeEvent, summaryLines } from '../events'
import { t } from '../i18n'
import { awardLine, summaryAwards } from '../summary'

const props = defineProps<{ summary: Summary }>()
const emit = defineEmits<{ close: [] }>()

const lines = computed(() => summaryLines(props.summary.counts))
const awards = computed(() => summaryAwards(props.summary))

function when(at: string): string {
  return at.replace('T', ' ').replace(/:\d\dZ$/, '')
}
</script>

<template>
  <div class="pixel-box summary" role="dialog" :aria-label="t('panels.summaryAria')" data-testid="summary">
    <button class="close" :aria-label="t('panels.summaryClose')" @click="emit('close')">×</button>
    <h3>{{ t('panels.summaryTitle') }}</h3>
    <p v-if="lines.length" class="counts">{{ lines.join(' · ') }}</p>
    <p v-for="a in awards" :key="a.ledgerId" class="counts" data-testid="summary-award">{{ awardLine(a) }}</p>
    <ol class="list">
      <li v-for="e in summary.recent" :key="e.seq">
        <span class="muted">#{{ e.seq }} {{ when(e.occurredAt) }} · {{ e.actor }}</span><br />
        {{ describeEvent(e.payload) }}
        <span v-if="e.content" class="quote" :class="{ hidden: e.content.hidden }">{{ t('history.quote', { name: e.content.text }) }}</span>
      </li>
    </ol>
    <button class="btn" data-testid="summary-close" @click="emit('close')">{{ t('panels.summaryOk') }}</button>
  </div>
</template>

<style scoped>
.summary {
  /* 位置由父组件给 */
  width: min(360px, calc(100vw - 24px)); max-height: calc(100vh - 200px); overflow-y: auto;
  padding: 14px; font-size: 12px;
}
.summary h3 { font-size: 24px; margin-right: 40px; }
.close { position: absolute; right: 8px; top: 6px; background: none; color: var(--ink); font-size: 24px; line-height: 1; padding: 2px 6px; }
.counts { color: var(--btn); }
.list { list-style: none; padding: 0; margin: 0 0 12px; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); overflow-wrap: anywhere; }
.quote.hidden { opacity: .6; }
</style>
