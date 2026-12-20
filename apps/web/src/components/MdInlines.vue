<script setup lang="ts">
// 安全 Markdown 的行内节点：只做文本插值，不生成任何链接、图片或 HTML。
import type { MdInline } from '../artifacts'
import { t } from '../i18n'

defineProps<{ nodes: MdInline[] }>()
</script>

<template>
  <template v-for="(n, i) in nodes" :key="i">
    <strong v-if="n.t === 'strong'">{{ n.text }}</strong>
    <em v-else-if="n.t === 'em'">{{ n.text }}</em>
    <code v-else-if="n.t === 'code'">{{ n.text }}</code>
    <span v-else-if="n.t === 'image'" class="omitted">{{ t('artifacts.imageOmitted', { alt: n.text }) }}</span>
    <template v-else>{{ n.text }}</template>
  </template>
</template>

<style scoped>
code { padding: 0 3px; border-radius: 4px; background: var(--slot); }
.omitted { opacity: .7; }
</style>
