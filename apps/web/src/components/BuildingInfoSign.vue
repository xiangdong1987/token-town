<script setup lang="ts">
// 点中贡献装饰时的信息牌：名称、店名/建筑名与署名（纯文本，不是链接）。
import { computed } from 'vue'
import type { Building } from '../api'
import { bylineText, infoSignFor } from '../labels'
import { t } from '../i18n'

const props = defineProps<{ building: Building }>()
defineEmits<{ close: [] }>()
const sign = computed(() => infoSignFor(props.building.kind))
</script>

<template>
  <div v-if="sign" class="pixel-box info-card" data-testid="building-info">
    <button class="close" :aria-label="t('island.closePanel')" @click="$emit('close')">×</button>
    <b>{{ sign.title }}</b><template v-if="building.name"> · {{ building.name }}</template>
    <span class="by muted" data-testid="byline">{{ bylineText(sign.byline) }}</span>
  </div>
</template>

<style scoped>
.info-card { position: absolute; z-index: 1; left: 20px; bottom: 150px; padding: 8px 32px 8px 12px; font-size: 12px; max-width: 300px; overflow-wrap: anywhere; }
.by { display: block; margin-top: 2px; font-size: 11px; }
.close { position: absolute; right: 2px; top: 2px; background: none; color: var(--ink); font-size: 20px; line-height: 1; padding: 2px 6px; }
@media (max-width: 860px) {
  .info-card { left: 12px; right: 12px; bottom: 140px; max-width: none; }
}
</style>
