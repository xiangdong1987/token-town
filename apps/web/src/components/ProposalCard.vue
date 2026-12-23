<script setup lang="ts">
// 一个 AI 提交的方案：逐项动作与花费、合计、确认后余额、到期倒计时；确认时带上所显示内容的摘要。
// 提案里的文字来自 AI / 其他玩家，一律按文本插值显示。
import { computed, ref } from 'vue'
import { ApiError, type Proposal, api } from '../api'
import { t } from '../i18n'
import {
  type NoteContext,
  countdown,
  formatTime,
  proposalBalanceAfter,
  proposalErrorText,
  proposalLines,
  proposalTitle,
  proposalTotal,
} from '../proposals'

const props = defineProps<{
  proposal: Proposal
  balance: number
  nowMs: number
  /** 回放中只能看。 */
  canWrite: boolean
  /** 正在显示的岛。 */
  islandId: number
  /** 玩家自己的岛。 */
  ownIslandId?: number | null
  /** 某岛某条岛史的说明（手记提案用）。 */
  about?: NoteContext['about']
}>()
const emit = defineEmits<{
  /** 确认 / 拒绝结束。ok：成功；text：给玩家看的结果。 */
  settled: [ok: boolean, text: string, proposal: Proposal]
  visit: [islandId: number]
  /** 作品提案：打开作品卡预览。 */
  preview: [proposal: Proposal]
}>()

const busy = ref(false)
/** 已成功确认 / 拒绝：等列表重读把卡拿掉之前保持禁用。 */
const done = ref(false)
const lines = computed(() =>
  proposalLines(props.proposal, { shownIslandId: props.islandId, ownIslandId: props.ownIslandId, about: props.about }),
)
const total = computed(() => proposalTotal(props.proposal))
const after = computed(() => proposalBalanceAfter(props.proposal, props.balance))
const left = computed(() => countdown(props.proposal.expiresAt, props.nowMs))
/** 方案涉及的岛（购买是卖家的岛）。 */
const targetIsland = computed(() =>
  props.proposal.kind === 'buy' ? props.proposal.preview.sellerIslandId : props.proposal.payload.islandId,
)

async function confirm() {
  if (busy.value || done.value || !left.value) return
  busy.value = true
  const p = props.proposal
  try {
    await api.confirmProposal(p.id, p.digest)
    done.value = true
    const text =
      p.kind === 'artifact' ? t('proposals.artifactPublished', { title: p.payload.title }) : t('proposals.executed', { title: proposalTitle(p) })
    emit('settled', true, text, p)
  } catch (e) {
    emit('settled', false, e instanceof ApiError ? proposalErrorText(e.code, e.message) : t('proposals.netConfirm'), p)
  } finally {
    busy.value = false
  }
}

async function reject() {
  if (busy.value || done.value) return
  busy.value = true
  const p = props.proposal
  try {
    await api.rejectProposal(p.id)
    done.value = true
    emit('settled', true, t('proposals.rejected'), p)
  } catch (e) {
    emit('settled', false, e instanceof ApiError ? proposalErrorText(e.code, e.message) : t('proposals.netReject'), p)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <article class="card" :class="{ gone: !left }" data-testid="proposal-card">
    <header>
      <span class="badge">{{ proposalTitle(proposal) }}</span>
      <span class="from" :title="proposal.grant.label">{{ t('proposals.from', { label: proposal.grant.label }) }}</span>
      <span class="timer" :class="{ late: !left }" data-testid="proposal-countdown">{{ left ? t('proposals.timeLeft', { time: left }) : t('proposals.expired') }}</span>
    </header>
    <p class="muted">{{ t('proposals.submittedAt', { time: formatTime(proposal.createdAt) }) }}</p>

    <ul class="lines">
      <li v-for="(l, i) in lines" :key="i" :class="{ text: i === 1 && (proposal.kind === 'note' || (proposal.kind === 'wonder' && proposal.payload.description.trim())) }">
        <span class="what">{{ l.text }}</span>
        <span v-if="l.cost !== null" class="cost">{{ l.cost }}</span>
      </li>
    </ul>
    <div class="total">
      <span>{{ t('proposals.totalPre') }} <b data-testid="proposal-total">{{ total }}</b> {{ t('proposals.coinUnit') }}</span>
      <span v-if="after < 0" class="short">{{ t('proposals.after') }} <b data-testid="proposal-after">{{ t('proposals.short') }}</b></span>
      <span v-else>{{ t('proposals.after') }} <b data-testid="proposal-after">{{ after }}</b></span>
    </div>
    <p v-if="proposal.kind === 'apply'" class="muted">{{ t('proposals.maxSpendNote', { max: proposal.payload.maxSpend }) }}</p>
    <p v-else-if="proposal.kind === 'buy'" class="muted">{{ t('proposals.buyNote') }}</p>
    <template v-else-if="proposal.kind === 'artifact'">
      <p class="private" data-testid="proposal-artifact-private">{{ t('proposals.artifactOnlyMe') }}</p>
      <p class="muted">{{ t('artifacts.draftCheck') }}</p>
      <p v-if="proposal.payload.format === 'html'" class="muted">{{ t('artifacts.sourceVisible') }}</p>
      <button v-if="targetIsland === islandId && canWrite" class="btn" :disabled="busy || done || !left" data-testid="proposal-artifact-open" @click="emit('preview', proposal)">
        {{ t('proposals.artifactOpen') }}
      </button>
    </template>

    <button v-if="targetIsland !== islandId" class="link" @click="emit('visit', targetIsland)">
      {{
        proposal.kind === 'buy'
          ? t('proposals.visitShop')
          : proposal.kind === 'apply' || proposal.kind === 'wonder'
            ? t('proposals.backPreview')
            : t('proposals.backHome')
      }}
    </button>
    <p v-else-if="proposal.kind === 'apply' && proposal.payload.actions.some((a) => a.type === 'build')" class="muted">
      {{ t('proposals.previewHint') }}
    </p>
    <p v-else-if="proposal.kind === 'wonder' && canWrite" class="muted">{{ t('proposals.wonderPreviewHint') }}</p>

    <div v-if="canWrite" class="actions">
      <button v-if="proposal.kind !== 'artifact'" class="btn" :disabled="busy || done || !left" data-testid="proposal-confirm" @click="confirm">
        {{
          busy
            ? t('proposals.busy')
            : total > 0
              ? t('proposals.confirmCost', { cost: total })
              : t('proposals.confirm')
        }}
      </button>
      <button class="btn ghost" :disabled="busy || done" data-testid="proposal-reject" @click="reject">{{ t('proposals.reject') }}</button>
    </div>
    <p v-else class="muted">{{ t('proposals.replayOnly') }}</p>
  </article>
</template>

<style scoped>
.card { padding: 10px 12px; margin: 10px 0; border-radius: var(--r-ctl); background: var(--hi); box-shadow: inset 0 0 0 3px var(--slot-line); line-height: 1.7; }
.card.gone { opacity: .6; }
header { display: flex; gap: 6px; align-items: baseline; min-width: 0; }
.badge { flex: none; padding: 1px 6px; border-radius: var(--r-chip); background: var(--accent); color: var(--btn-ink); }
.from { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.timer { flex: none; }
.timer.late { color: var(--bad); }
.short { color: var(--bad); }
.private { display: inline-block; padding: 0 6px; border-radius: var(--r-chip); background: var(--slot); box-shadow: inset 0 0 0 2px var(--accent); }
.card p { margin: 4px 0; }
.lines { list-style: none; padding: 4px 0 0; margin: 6px 0; border-top: 2px dashed var(--slot-line); }
.lines li { display: flex; gap: 8px; align-items: baseline; padding: 2px 0; }
.lines .what { flex: 1; min-width: 0; overflow-wrap: anywhere; }
.lines li.text .what { white-space: pre-wrap; border-radius: var(--r-chip); background: var(--slot); padding: 2px 6px; }
.cost { flex: none; }
.total { display: flex; justify-content: space-between; border-top: 2px dashed var(--slot-line); padding-top: 4px; }
.actions { display: flex; gap: 12px; margin-top: 8px; }
</style>
