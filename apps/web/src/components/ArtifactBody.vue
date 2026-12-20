<script setup lang="ts">
// 作品正文：按格式安全显示。
// - PNG：通过签名与尺寸检查后才显示，可放大；
// - Markdown：安全子集，结构化节点 + 文本插值；
// - HTML：隔离环境未验收前不执行，只显示转义源码。
// 这里绝不使用 v-html / iframe，也不加载任何外部资源。
import { computed, ref, watch } from 'vue'
import type { ArtifactFormat } from '../api'
import { ARTIFACT_RUNTIME_ENABLED, inspectPng, parseMarkdown } from '../artifacts'
import { t } from '../i18n'
import MdInlines from './MdInlines.vue'

const props = defineProps<{ format: ArtifactFormat; content: string; title: string }>()

const zoomed = ref(false)
const sourceOpen = ref(false)
watch(
  () => props.content,
  () => {
    zoomed.value = false
    sourceOpen.value = false
  },
)

const png = computed(() => (props.format === 'png' ? inspectPng(props.content) : null))
const src = computed(() => (png.value ? `data:image/png;base64,${props.content}` : null))
const blocks = computed(() => (props.format === 'markdown' ? parseMarkdown(props.content) : []))
/** 放大：整数倍，最长边不超过 512 像素。 */
const scale = computed(() => {
  const p = png.value
  if (!p) return 1
  const side = Math.max(p.width, p.height)
  return zoomed.value ? Math.max(1, Math.floor(512 / side)) : Math.max(1, Math.min(4, Math.floor(256 / side)))
})
</script>

<template>
  <div class="body" :class="format" data-testid="artifact-body">
    <template v-if="format === 'png'">
      <button
        v-if="src && png"
        type="button"
        class="pic"
        :class="{ zoomed }"
        :aria-label="zoomed ? t('artifacts.zoomOut') : t('artifacts.zoomIn')"
        :aria-pressed="zoomed"
        @click="zoomed = !zoomed"
      >
        <img :src="src" :alt="title" :width="png.width * scale" :height="png.height * scale" draggable="false" />
      </button>
      <p v-else class="error" data-testid="artifact-bad-image">{{ t('artifacts.badImage') }}</p>
    </template>

    <div v-else-if="format === 'markdown'" class="md" tabindex="0">
      <template v-for="(b, i) in blocks" :key="i">
        <p v-if="b.t === 'h'" class="h" :class="`h${b.level}`" role="heading" :aria-level="b.level + 2"><MdInlines :nodes="b.inl" /></p>
        <p v-else-if="b.t === 'p'"><MdInlines :nodes="b.inl" /></p>
        <ul v-else-if="b.t === 'ul'"><li v-for="(it, j) in b.items" :key="j"><MdInlines :nodes="it" /></li></ul>
        <ol v-else-if="b.t === 'ol'"><li v-for="(it, j) in b.items" :key="j"><MdInlines :nodes="it" /></li></ol>
        <blockquote v-else-if="b.t === 'quote'"><MdInlines :nodes="b.inl" /></blockquote>
        <pre v-else-if="b.t === 'code'"><code>{{ b.text }}</code></pre>
        <hr v-else />
      </template>
    </div>

    <template v-else>
      <!-- ARTIFACT_RUNTIME_ENABLED 为假：不提供「开始体验」，只给源码 -->
      <p v-if="!ARTIFACT_RUNTIME_ENABLED" class="notice" data-testid="artifact-html-disabled">{{ t('artifacts.htmlDisabled') }}</p>
      <p class="muted">{{ t('artifacts.sourceVisible') }}</p>
      <button type="button" class="btn ghost" :aria-expanded="sourceOpen" data-testid="artifact-source" @click="sourceOpen = !sourceOpen">
        {{ sourceOpen ? t('artifacts.hideSource') : t('artifacts.showSource') }}
      </button>
      <pre v-if="sourceOpen" class="source" tabindex="0"><code>{{ content }}</code></pre>
    </template>
  </div>
</template>

<style scoped>
.body { overflow-wrap: anywhere; }
.pic { display: block; margin: 0 auto; padding: 6px; border-radius: var(--r-ctl); background: var(--slot); box-shadow: inset 0 0 0 3px var(--slot-line); cursor: zoom-in; max-width: 100%; overflow: auto; }
.pic.zoomed { cursor: zoom-out; }
.pic img { display: block; image-rendering: pixelated; max-width: none; }
.md { line-height: 1.8; }
.md p { margin: 6px 0; white-space: pre-wrap; }
.md .h { margin: 10px 0 4px; color: var(--btn); }
.md .h1 { font-size: 24px; }
.md .h2 { font-size: 18px; }
.md .h3 { font-size: 14px; font-weight: bold; }
.md ul, .md ol { margin: 6px 0; padding-left: 20px; }
.md blockquote { margin: 6px 0; padding: 2px 8px; border-left: 3px solid var(--slot-line); white-space: pre-wrap; opacity: .85; }
.md hr { border: 0; border-top: 2px dashed var(--slot-line); margin: 10px 0; }
pre { margin: 6px 0; padding: 6px 8px; border-radius: var(--r-ctl); background: var(--slot); overflow: auto; white-space: pre; font: inherit; font-size: 12px; line-height: 1.5; }
.source { max-height: 50vh; }
.notice { margin: 4px 0 8px; padding: 6px 8px; border-radius: var(--r-ctl); background: var(--hi); box-shadow: inset 0 0 0 3px var(--accent); }
</style>
