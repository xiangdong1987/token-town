<script setup lang="ts">
import { locale, setLocale, t } from '../i18n'
</script>

<template>
  <div class="locale-switch" role="group" :aria-label="t('common.language')">
    <button type="button" :aria-pressed="locale === 'zh'" :class="{ sel: locale === 'zh' }" lang="zh-CN" @click="setLocale('zh')">中文</button>
    <button type="button" :aria-pressed="locale === 'en'" :class="{ sel: locale === 'en' }" lang="en" @click="setLocale('en')">EN</button>
  </div>
</template>

<style scoped>
.locale-switch { display: inline-flex; gap: 4px; }
.locale-switch button { background: none; color: var(--ink); border: 2px solid var(--line); border-radius: var(--r-chip); padding: 2px 8px; font: inherit; cursor: pointer; }
.locale-switch button.sel { background: var(--line); color: var(--btn-ink); }
</style>
