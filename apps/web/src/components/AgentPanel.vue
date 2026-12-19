<script setup lang="ts">
// 「连接 AI」：创建凭据（明文令牌只在创建后显示一次）、列出与撤销凭据。
// 令牌只放在本组件的内存状态里：不写 localStorage / sessionStorage、不进网址；
// 点「我已保存」或关闭本框（组件卸载）即丢弃。
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { type AgentGrant, ApiError, type GrantScope, type NewAgentGrant, api } from '../api'
import { LABEL_MAX, TTL_OPTIONS, formatTime, grantState, scopeName } from '../proposals'

const emit = defineEmits<{ close: []; revoked: [] }>()

const scope = ref<GrantScope>('propose')
const label = ref('')
const ttl = ref(24)
const creating = ref(false)
const createError = ref('')
/** 刚创建的凭据（含明文令牌）。 */
const created = ref<NewAgentGrant | null>(null)
const copied = ref(false)

const grants = ref<AgentGrant[]>([])
const listError = ref('')
/** 正在确认撤销的凭据。 */
const revoking = ref<number | null>(null)
const revokeBusy = ref(false)
const now = ref(Date.now())

const labelLength = () => [...label.value.trim()].length

async function loadGrants() {
  listError.value = ''
  try {
    grants.value = (await api.grants()).items
    now.value = Date.now()
  } catch (e) {
    listError.value = e instanceof ApiError ? e.message : '凭据列表读取失败'
  }
}

async function create() {
  const n = labelLength()
  if (creating.value || n < 1 || n > LABEL_MAX) return
  creating.value = true
  createError.value = ''
  try {
    created.value = await api.createGrant(scope.value, label.value.trim(), ttl.value)
    copied.value = false
    label.value = ''
    await loadGrants()
  } catch (e) {
    createError.value = e instanceof ApiError ? e.message : '网络中断，凭据可能没有创建，请刷新列表看看'
    void loadGrants()
  } finally {
    creating.value = false
  }
}

async function copyToken() {
  if (!created.value) return
  try {
    await navigator.clipboard.writeText(created.value.token)
    copied.value = true
  } catch {
    copied.value = false
    createError.value = '复制失败，请手动选中凭据复制'
  }
}

/** 丢弃明文令牌。 */
function forgetToken() {
  created.value = null
  copied.value = false
}

async function revoke(id: number) {
  if (revokeBusy.value) return
  revokeBusy.value = true
  try {
    await api.revokeGrant(id)
    revoking.value = null
    emit('revoked')
  } catch (e) {
    listError.value = e instanceof ApiError ? e.message : '网络中断，请刷新列表确认是否已撤销'
  } finally {
    revokeBusy.value = false
    await loadGrants()
  }
}

function close() {
  forgetToken()
  emit('close')
}

/** 点遮罩关闭；正显示令牌时不关，免得误点丢掉它（只能点 × 或「我已保存」）。 */
function onScrim() {
  if (!created.value) close()
}

function selectAll(e: Event) {
  ;(e.target as HTMLInputElement).select()
}

onMounted(loadGrants)
onBeforeUnmount(forgetToken)
</script>

<template>
  <div class="scrim" @click.self="onScrim">
    <div class="pixel-box dialog" role="dialog" aria-modal="true" aria-labelledby="agent-title" data-testid="agent-panel">
      <button class="close" aria-label="关闭" @click="close">×</button>
      <h3 id="agent-title">连接 AI</h3>
      <p class="muted">把你自己的 AI 客户端（例如 Claude Code）接进来。AI 只能读取和提出方案，每个方案都要你在这里确认才会执行。</p>

      <section v-if="created" class="token-box" data-testid="new-token" aria-live="polite">
        <h4>凭据已创建：{{ created.label }}</h4>
        <p class="warn">这串凭据只显示这一次，关掉就看不到了。</p>
        <div class="token-row">
          <input class="token" readonly :value="created.token" aria-label="新凭据" spellcheck="false" autocomplete="off" @focus="selectAll" />
          <button class="btn" data-testid="copy-token" @click="copyToken">{{ copied ? '已复制' : '复制' }}</button>
        </div>
        <ol class="steps">
          <li>构建本地程序：在仓库根目录运行 <code>just mcp-build</code></li>
          <li>运行 <code>town-mcp login</code>，粘贴凭据后回车（存进系统钥匙串）</li>
          <li>在 Claude Code 里添加：<code>claude mcp add town -- /绝对路径/town-mcp</code></li>
        </ol>
        <p class="muted">详细说明见仓库 docs/connect-ai.md。凭据不要写进配置文件或发给别人；丢了就撤销后重建。</p>
        <button class="btn ghost" @click="forgetToken">我已保存，隐藏凭据</button>
      </section>

      <form v-else class="create" @submit.prevent="create">
        <h4>新建凭据</h4>
        <div class="field" role="radiogroup" aria-label="范围">
          <label class="radio"><input v-model="scope" type="radio" value="read" /> 只读：AI 只能查看</label>
          <label class="radio"><input v-model="scope" type="radio" value="propose" /> 读取＋提案：AI 还能提交方案（仍要你确认）</label>
        </div>
        <label>
          名称
          <input v-model="label" :maxlength="LABEL_MAX + 8" placeholder="例如 Claude Code · 笔记本" data-testid="grant-label" />
        </label>
        <label>
          有效期
          <select v-model.number="ttl">
            <option v-for="o in TTL_OPTIONS" :key="o.hours" :value="o.hours">{{ o.label }}</option>
          </select>
        </label>
        <p v-if="labelLength() > LABEL_MAX" class="error">名称最多 {{ LABEL_MAX }} 个字</p>
        <button class="btn" :disabled="creating || labelLength() < 1 || labelLength() > LABEL_MAX" data-testid="create-grant">
          {{ creating ? '创建中…' : '创建凭据' }}
        </button>
      </form>
      <p v-if="createError" class="error">{{ createError }}</p>

      <section class="grants">
        <h4>我的凭据</h4>
        <p v-if="listError" class="error">{{ listError }}</p>
        <p v-if="!grants.length && !listError" class="muted">还没有凭据</p>
        <ul class="list">
          <li v-for="g in grants" :key="g.id" :class="{ dead: grantState(g, now) !== 'active' }" data-testid="grant-row">
            <div class="head">
              <span class="badge">{{ scopeName(g.scope) }}</span>
              <span class="name" :title="g.label">{{ g.label }}</span>
            </div>
            <span class="muted">
              <template v-if="grantState(g, now) === 'revoked'">已撤销 · {{ formatTime(g.revokedAt ?? '') }}</template>
              <template v-else-if="grantState(g, now) === 'expired'">已过期 · {{ formatTime(g.expiresAt) }}</template>
              <template v-else>到期 {{ formatTime(g.expiresAt) }}</template>
              · {{ g.lastUsedAt ? `最近使用 ${formatTime(g.lastUsedAt)}` : '还没用过' }}
            </span>
            <div v-if="grantState(g, now) === 'active'" class="revoke">
              <template v-if="revoking === g.id">
                <span>撤销后 AI 立即无法使用它，它提交的待确认方案也会作废。</span>
                <div class="actions">
                  <button class="btn" :disabled="revokeBusy" data-testid="revoke-confirm" @click="revoke(g.id)">确定撤销</button>
                  <button class="btn ghost" @click="revoking = null">取消</button>
                </div>
              </template>
              <button v-else class="link" data-testid="revoke" @click="revoking = g.id">撤销</button>
            </div>
          </li>
        </ul>
      </section>
    </div>
  </div>
</template>

<style scoped>
.scrim { position: fixed; inset: 0; z-index: 10; display: grid; place-items: center; padding: 20px; background: rgb(20 12 6 / 45%); }
.dialog {
  position: relative; width: 100%; max-width: 400px; max-height: calc(100vh - 40px); overflow-y: auto; overscroll-behavior: contain;
  padding: 16px 18px; font-size: 12px; line-height: 1.6;
}
.dialog h3 { font-size: 24px; color: var(--btn); margin-right: 40px; }
.close { position: absolute; right: 8px; top: 6px; background: none; color: var(--ink); font-size: 24px; line-height: 1; padding: 2px 6px; }
h4 { margin: 12px 0 6px; }
.create, .token-box, .grants { border-top: 3px dashed var(--slot-line); margin-top: 12px; }
.radio { display: flex; gap: 6px; align-items: baseline; margin: 4px 0; }
.radio input { width: auto; margin: 0; box-shadow: none; }
.warn { color: var(--bad); }
.token-row { display: flex; gap: 10px; align-items: center; }
.token { flex: 1; min-width: 0; margin-top: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.steps { padding-left: 18px; margin: 8px 0; }
.steps li { margin: 4px 0; overflow-wrap: anywhere; }
code { background: var(--slot); padding: 0 4px; overflow-wrap: anywhere; }
.list { list-style: none; padding: 0; margin: 0; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); overflow-wrap: anywhere; }
.list li.dead { opacity: .6; }
.head { display: flex; gap: 6px; align-items: baseline; min-width: 0; }
.name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.badge { flex: none; padding: 1px 6px; background: var(--accent); color: var(--btn-ink); }
.revoke { margin-top: 4px; }
.actions { display: flex; gap: 12px; margin-top: 6px; }
</style>
