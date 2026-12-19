<script setup lang="ts">
// 一个 AI 提交的方案：逐项动作与花费、合计、确认后余额、到期倒计时；确认时带上所显示内容的摘要。
// 提案里的文字来自 AI / 其他玩家，一律按文本插值显示。
import { computed, ref } from 'vue'
import { ApiError, type Proposal, api } from '../api'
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
    emit('settled', true, `已执行 AI 方案「${proposalTitle(p)}」`, p)
  } catch (e) {
    emit('settled', false, e instanceof ApiError ? proposalErrorText(e.code, e.message) : '网络中断，请看列表确认方案是否已执行', p)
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
    emit('settled', true, '已拒绝这个方案，没有花费任何东西', p)
  } catch (e) {
    emit('settled', false, e instanceof ApiError ? proposalErrorText(e.code, e.message) : '网络中断，请看列表确认方案状态', p)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <article class="card" :class="{ gone: !left }" data-testid="proposal-card">
    <header>
      <span class="badge">{{ proposalTitle(proposal) }}</span>
      <span class="from" :title="proposal.grant.label">来自 {{ proposal.grant.label }}</span>
      <span class="timer" :class="{ late: !left }" data-testid="proposal-countdown">{{ left ? `剩 ${left}` : '已过期' }}</span>
    </header>
    <p class="muted">提交于 {{ formatTime(proposal.createdAt) }}</p>

    <ul class="lines">
      <li v-for="(l, i) in lines" :key="i" :class="{ text: proposal.kind === 'note' && i === 1 }">
        <span class="what">{{ l.text }}</span>
        <span v-if="l.cost !== null" class="cost">{{ l.cost }}</span>
      </li>
    </ul>
    <div class="total">
      <span>合计 <b data-testid="proposal-total">{{ total }}</b> 币</span>
      <span v-if="after < 0" class="short">确认后余 <b data-testid="proposal-after">余额不足</b></span>
      <span v-else>确认后余 <b data-testid="proposal-after">{{ after }}</b></span>
    </div>
    <p v-if="proposal.kind === 'apply'" class="muted">AI 申报的花费上限 {{ proposal.payload.maxSpend }} 币；金额按提案时预演，确认时会重新核对。</p>
    <p v-else-if="proposal.kind === 'buy'" class="muted">价格变了会拒绝执行，不会多扣钱。</p>

    <button v-if="targetIsland !== islandId" class="link" @click="emit('visit', targetIsland)">
      {{ proposal.kind === 'buy' ? '去这家店看看' : proposal.kind === 'apply' ? '回到我的岛查看预览' : '回到我的岛' }}
    </button>
    <p v-else-if="proposal.kind === 'apply' && proposal.payload.actions.some((a) => a.type === 'build')" class="muted">
      地图上半透明的建筑就是这个方案要建的。
    </p>

    <div v-if="canWrite" class="actions">
      <button class="btn" :disabled="busy || done || !left" data-testid="proposal-confirm" @click="confirm">
        {{ busy ? '处理中…' : total > 0 ? `确认 · 花 ${total} 币` : '确认' }}
      </button>
      <button class="btn ghost" :disabled="busy || done" data-testid="proposal-reject" @click="reject">拒绝</button>
    </div>
    <p v-else class="muted">回放中只能看，回到现在才能确认或拒绝。</p>
  </article>
</template>

<style scoped>
.card { padding: 8px 10px; margin: 8px 0; background: var(--hi); box-shadow: inset 0 0 0 3px var(--slot-line); line-height: 1.7; }
.card.gone { opacity: .6; }
header { display: flex; gap: 6px; align-items: baseline; min-width: 0; }
.badge { flex: none; padding: 1px 6px; background: var(--accent); color: var(--btn-ink); }
.from { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.timer { flex: none; }
.timer.late { color: var(--bad); }
.short { color: var(--bad); }
.card p { margin: 4px 0; }
.lines { list-style: none; padding: 0; margin: 6px 0; border-top: 3px dashed var(--slot-line); }
.lines li { display: flex; gap: 8px; align-items: baseline; padding: 2px 0; }
.lines .what { flex: 1; min-width: 0; overflow-wrap: anywhere; }
.lines li.text .what { white-space: pre-wrap; background: var(--slot); padding: 2px 6px; }
.cost { flex: none; }
.total { display: flex; justify-content: space-between; border-top: 3px dashed var(--slot-line); padding-top: 4px; }
.actions { display: flex; gap: 12px; margin-top: 8px; }
</style>
