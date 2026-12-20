<script setup lang="ts">
// 回放横幅：醒目提示当前看的是过去的只读快照，并可回到现在。
import { t } from '../i18n'
defineProps<{ seq: number; label: string | null }>()
const emit = defineEmits<{ exit: [] }>()
</script>

<template>
  <div class="pixel-box replay-bar" role="status" data-testid="replay-bar">
    <span class="title">{{ t('panels.replayTitle', { seq }) }}</span>
    <span v-if="label" class="muted">{{ label }}</span>
    <button class="btn" data-testid="replay-exit" @click="emit('exit')">{{ t('panels.replayExit') }}</button>
  </div>
</template>

<style scoped>
.replay-bar {
  display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
  padding: 8px 12px; font-size: 12px; line-height: 1.5;
  background: var(--hi); box-shadow:
    0 0 0 4px var(--line), 0 5px 0 4px var(--lift),
    inset 0 0 0 3px var(--accent);
  animation: pop-in .14s ease-out;
}
.title { font-size: 24px; color: var(--btn); white-space: nowrap; }
.muted { min-width: 0; overflow-wrap: anywhere; }
</style>
