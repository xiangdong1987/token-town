<script setup lang="ts">
// 回放横幅：醒目提示当前看的是过去的只读快照，并可回到现在。
defineProps<{ seq: number; label: string | null }>()
const emit = defineEmits<{ exit: [] }>()
</script>

<template>
  <div class="pixel-box replay-bar" role="status" data-testid="replay-bar">
    <span class="title">回放中 · 第 {{ seq }} 条 · 只读</span>
    <span v-if="label" class="muted">{{ label }}</span>
    <button class="btn" data-testid="replay-exit" @click="emit('exit')">回到现在</button>
  </div>
</template>

<style scoped>
.replay-bar {
  display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
  padding: 8px 12px; font-size: 12px;
  background: var(--hi); box-shadow:
    0 -4px 0 0 var(--line), 0 4px 0 0 var(--line), -4px 0 0 0 var(--line), 4px 0 0 0 var(--line),
    inset 0 0 0 3px var(--accent);
}
.title { font-size: 24px; color: var(--btn); white-space: nowrap; }
.muted { min-width: 0; overflow-wrap: anywhere; }
</style>
