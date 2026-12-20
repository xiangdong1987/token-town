<script setup lang="ts">
// 作品卡：公开版与草稿共用。正文区只显示内容；发布、退回、关闭都在卡片自己的底栏里，
// 正文无法绘制或触发它们。关闭（按钮、点遮罩、Esc、返回键）后把键盘焦点还给打开前的元素，
// 地图镜头与缩放不受影响（作品卡是盖在地图上的 DOM 层）。
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import type { Artifact, Proposal } from '../api'
import { FORMAT_ICON, contentBytes, formatBytes } from '../artifacts'
import { t } from '../i18n'
import { countdown, formatName } from '../proposals'
import { kindName } from '../events'
import ArtifactBody from './ArtifactBody.vue'

type Draft = Extract<Proposal, { kind: 'artifact' }>

const props = defineProps<{
  /** 公开版；null 表示已撤展（草稿模式下不用）。 */
  artifact: Artifact | null
  revision: number | null
  ownerName: string
  /** 草稿模式：岛主自己的待确认提案。 */
  draft?: Draft | null
  nowMs: number
  /** 可以发布 / 退回（本人、不在回放中）。 */
  canDecide?: boolean
  busy?: boolean
  error?: string
}>()
const emit = defineEmits<{ close: []; publish: [p: Draft]; reject: [p: Draft] }>()

const shown = computed<Artifact | null>(() => {
  const d = props.draft
  if (d) return { ...d.payload, x: d.preview.x, y: d.preview.y }
  return props.artifact
})
const left = computed(() => (props.draft ? countdown(props.draft.expiresAt, props.nowMs) : null))
const size = computed(() => (props.draft ? props.draft.preview.bytes : shown.value ? contentBytes(shown.value) : 0))

const dialog = ref<HTMLElement>()
const closeBtn = ref<HTMLButtonElement>()
let returnFocus: HTMLElement | null = null
let poppedByBack = false
const STATE_MARK = 'ttArtifactCard'

function close() {
  emit('close')
}

function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    // 先退出作品，不让 Esc 落到地图或其他面板
    e.preventDefault()
    e.stopPropagation()
    close()
  } else if (e.key === 'Tab') trapTab(e)
}

/** 焦点在卡片内循环。 */
function trapTab(e: KeyboardEvent) {
  const root = dialog.value
  if (!root) return
  const items = [...root.querySelectorAll<HTMLElement>('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')].filter(
    (el) => !el.hasAttribute('disabled') && el.offsetParent !== null,
  )
  if (!items.length) return
  const first = items[0]
  const last = items[items.length - 1]
  if (e.shiftKey && document.activeElement === first) {
    e.preventDefault()
    last.focus()
  } else if (!e.shiftKey && document.activeElement === last) {
    e.preventDefault()
    first.focus()
  } else if (!root.contains(document.activeElement)) {
    e.preventDefault()
    first.focus()
  }
}

/** 返回键（手机、浏览器后退）优先关闭作品卡，而不是离开这座岛。 */
function onPop() {
  poppedByBack = true
  close()
}

onMounted(async () => {
  returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
  window.addEventListener('keydown', onKey, true)
  history.pushState({ ...(history.state ?? {}), [STATE_MARK]: true }, '')
  window.addEventListener('popstate', onPop)
  await nextTick()
  closeBtn.value?.focus({ preventScroll: true })
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKey, true)
  window.removeEventListener('popstate', onPop)
  // 自己压入的历史记录还在顶上（不是被返回键或换岛弹掉的）就退回去，地址栏不留多余一格
  if (!poppedByBack && history.state?.[STATE_MARK]) history.back()
  if (returnFocus?.isConnected) returnFocus.focus({ preventScroll: true })
})
</script>

<template>
  <div class="scrim" @click.self="close">
    <div
      ref="dialog"
      class="pixel-box dialog"
      :class="{ draft: !!draft }"
      role="dialog"
      aria-modal="true"
      aria-labelledby="artifact-title"
      data-testid="artifact-dialog"
    >
      <p v-if="draft" class="frame" data-testid="artifact-draft-frame">{{ t('artifacts.draftFrame') }}</p>

      <template v-if="shown">
        <header>
          <span class="badge">{{ FORMAT_ICON[shown.format] }} {{ formatName(shown.format) }}</span>
          <h3 id="artifact-title">{{ shown.title }}</h3>
          <p class="muted">
            {{ t('artifacts.by', { name: ownerName }) }}
            <template v-if="!draft && revision !== null"> · {{ t('artifacts.revision', { n: revision }) }}</template>
          </p>
          <p v-if="shown.description" class="desc">{{ shown.description }}</p>
        </header>

        <dl v-if="draft" class="facts">
          <dd>{{ draft.preview.previousTitle ? t('proposals.artifactReplaces', { title: draft.preview.previousTitle }) : t('proposals.artifactFirst') }}</dd>
          <dd>{{ t('artifacts.draftScope') }}</dd>
          <dd>{{ t('artifacts.draftFile', { format: formatName(shown.format), size: formatBytes(size) }) }}</dd>
          <dd>{{ t('artifacts.at', { kind: kindName('studio'), x: draft.preview.x, y: draft.preview.y }) }}</dd>
          <dd class="check">{{ t('artifacts.draftCheck') }}</dd>
        </dl>

        <!-- 正文：不可信内容，只在这块区域里显示 -->
        <section class="content">
          <ArtifactBody :format="shown.format" :content="shown.content" :title="shown.title" />
        </section>
      </template>

      <template v-else>
        <h3 id="artifact-title">{{ t('artifacts.withdrawn') }}</h3>
        <p class="muted" data-testid="artifact-withdrawn">{{ t('artifacts.withdrawnHint') }}</p>
      </template>

      <p v-if="error" class="error" role="alert">{{ error }}</p>

      <footer>
        <template v-if="draft && canDecide">
          <button class="btn" :disabled="busy || !left" data-testid="artifact-publish" @click="emit('publish', draft)">
            {{ busy ? t('proposals.busy') : t('proposals.artifactPublish') }}
          </button>
          <button class="btn ghost" :disabled="busy" data-testid="artifact-reject" @click="emit('reject', draft)">{{ t('artifacts.reject') }}</button>
        </template>
        <button ref="closeBtn" class="btn ghost" data-testid="artifact-close" @click="close">
          {{ shown ? t('artifacts.close') : t('artifacts.backToIsland') }}
        </button>
        <span v-if="draft" class="timer" :class="{ late: !left }">{{ left ? t('artifacts.draftExpires', { time: left }) : t('artifacts.draftExpired') }}</span>
      </footer>
      <p class="muted hint">{{ t('artifacts.closeHint') }}</p>
    </div>
  </div>
</template>

<style scoped>
.scrim { position: fixed; inset: 0; z-index: 10; display: grid; place-items: center; padding: 20px; background: rgb(20 12 6 / 45%); animation: fade-in .14s ease-out; }
.dialog {
  display: flex; flex-direction: column; width: 100%; max-width: 560px; max-height: calc(100vh - 40px);
  padding: 16px 18px; font-size: 12px; line-height: 1.6;
  animation: pop-in .14s ease-out;
}
.dialog.draft { box-shadow: inset 0 0 0 3px var(--accent); outline: 3px dashed var(--accent); outline-offset: 4px; }
.frame { margin: 0 0 8px; padding: 2px 8px; align-self: flex-start; border-radius: var(--r-chip); background: var(--accent); color: var(--btn-ink); }
header h3 { margin: 6px 0 2px; font-size: 24px; color: var(--btn); overflow-wrap: anywhere; }
header p { margin: 2px 0; }
.desc { white-space: pre-wrap; overflow-wrap: anywhere; }
.badge { display: inline-block; padding: 1px 6px; border-radius: var(--r-chip); background: var(--accent); color: var(--btn-ink); }
.facts { margin: 8px 0; padding: 6px 0; border-top: 2px dashed var(--slot-line); border-bottom: 2px dashed var(--slot-line); }
.facts dd { margin: 0; overflow-wrap: anywhere; }
.facts .check { color: var(--bad); }
.content { flex: 1 1 auto; min-height: 0; overflow: auto; overscroll-behavior: contain; margin: 8px 0; }
footer { display: flex; flex-wrap: wrap; gap: 12px; align-items: center; margin-top: 8px; }
footer .btn { min-height: 36px; }
.timer { margin-left: auto; }
.timer.late { color: var(--bad); }
.hint { margin: 6px 0 0; }
@media (max-width: 860px) {
  .scrim { padding: 8px; }
  .dialog { max-height: calc(100vh - 16px); padding: 12px; }
  footer .btn { flex: 1 1 0; min-height: 44px; }
}
</style>
