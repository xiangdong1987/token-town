<script setup lang="ts">
// 「连接 AI」：创建凭据（明文令牌只在创建后显示一次）、列出与撤销凭据。
// 令牌只放在本组件的内存状态里：不写 localStorage / sessionStorage、不进网址；
// 点「我已保存」或关闭本框（组件卸载）即丢弃。
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { type AgentGrant, ApiError, type GrantScope, type NewAgentGrant, api } from '../api'
import { t } from '../i18n'
import { grantKindLabel, mcpCommand, mcpUrl } from '../oauth'
import { LABEL_MAX, TTL_OPTIONS, formatDate, formatTime, grantState, scopeName } from '../proposals'

const emit = defineEmits<{ close: []; revoked: [] }>()

const scope = ref<GrantScope>('propose')
const label = ref('')
const ttl = ref(24)
const creating = ref(false)
const createError = ref('')
/** 刚创建的凭据（含明文令牌）。 */
const created = ref<NewAgentGrant | null>(null)
const copied = ref(false)
const origin = location.origin
const command = mcpCommand(origin)
const url = mcpUrl(origin)
/** 刚复制的是哪一项（命令 / 地址）。 */
const copiedItem = ref<'command' | 'url' | null>(null)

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
    listError.value = e instanceof ApiError ? e.message : t('agent.listFailed')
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
    createError.value = e instanceof ApiError ? e.message : t('agent.createNet')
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
    createError.value = t('agent.copyFailed')
  }
}

async function copyText(item: 'command' | 'url') {
  try {
    await navigator.clipboard.writeText(item === 'command' ? command : url)
    copiedItem.value = item
  } catch {
    copiedItem.value = null
    listError.value = t('agent.copyTextFailed')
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
    listError.value = e instanceof ApiError ? e.message : t('agent.revokeNet')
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
      <button class="close" :aria-label="t('agent.close')" @click="close">×</button>
      <h3 id="agent-title">{{ t('agent.title') }}</h3>
      <p class="muted">{{ t('agent.intro') }}</p>

      <section class="connect" data-testid="remote-connect">
        <h4>{{ t('agent.remoteClaude') }}</h4>
        <div class="copy-row">
          <code class="cmd" data-testid="mcp-command">{{ command }}</code>
          <button class="btn" data-testid="copy-command" @click="copyText('command')">{{ copiedItem === 'command' ? t('agent.copied') : t('agent.copy') }}</button>
        </div>
        <p class="muted" data-testid="remove-old-town">{{ t('agent.removeOldTown') }} <code>claude mcp remove town</code></p>
        <p>{{ t('agent.thenMcpPre') }} <code>/mcp</code>{{ t('agent.thenMcpPost') }}</p>
        <h4>{{ t('agent.otherClients') }}</h4>
        <p>{{ t('agent.remoteUrl') }}</p>
        <div class="copy-row">
          <code class="cmd" data-testid="mcp-url">{{ url }}</code>
          <button class="btn" data-testid="copy-url" @click="copyText('url')">{{ copiedItem === 'url' ? t('agent.copied') : t('agent.copy') }}</button>
        </div>
      </section>

      <details class="advanced" :open="!!created">
        <summary>{{ t('agent.advanced') }}</summary>
        <section v-if="created" class="token-box" data-testid="new-token" aria-live="polite">
          <h4>{{ t('agent.created', { label: created.label }) }}</h4>
          <p class="warn">{{ t('agent.onceWarn') }}</p>
          <div class="token-row">
            <input class="token" readonly :value="created.token" :aria-label="t('agent.newToken')" spellcheck="false" autocomplete="off" @focus="selectAll" />
            <button class="btn" data-testid="copy-token" @click="copyToken">{{ copied ? t('agent.copied') : t('agent.copy') }}</button>
          </div>
          <p>{{ t('agent.localUsePre') }} <code>town-mcp</code>{{ t('agent.localUsePost') }}</p>
          <p class="muted">{{ t('agent.keepSecret') }}</p>
          <button class="btn ghost" @click="forgetToken">{{ t('agent.saved') }}</button>
        </section>

        <form v-else class="create" @submit.prevent="create">
          <h4>{{ t('agent.newGrant') }}</h4>
          <div class="field" role="radiogroup" :aria-label="t('agent.scope')">
            <label class="radio"><input v-model="scope" type="radio" value="read" /> {{ t('agent.scopeReadDesc') }}</label>
            <label class="radio"><input v-model="scope" type="radio" value="propose" /> {{ t('agent.scopeProposeDesc') }}</label>
          </div>
          <label>
            {{ t('agent.name') }}
            <input v-model="label" :maxlength="LABEL_MAX + 8" :placeholder="t('agent.namePlaceholder')" data-testid="grant-label" />
          </label>
          <label>
            {{ t('agent.ttl') }}
            <select v-model.number="ttl">
              <option v-for="o in TTL_OPTIONS" :key="o.hours" :value="o.hours">{{ o.label }}</option>
            </select>
          </label>
          <p v-if="labelLength() > LABEL_MAX" class="error">{{ t('agent.nameTooLong', { max: LABEL_MAX }) }}</p>
          <button class="btn" :disabled="creating || labelLength() < 1 || labelLength() > LABEL_MAX" data-testid="create-grant">
            {{ creating ? t('agent.creating') : t('agent.create') }}
          </button>
        </form>
        <p v-if="createError" class="error">{{ createError }}</p>
      </details>

      <section class="grants">
        <h4>{{ t('agent.mine') }}</h4>
        <p v-if="listError" class="error">{{ listError }}</p>
        <p v-if="!grants.length && !listError" class="muted">{{ t('agent.none') }}</p>
        <ul class="list">
          <li v-for="g in grants" :key="g.id" :class="{ dead: grantState(g, now) !== 'active' }" data-testid="grant-row">
            <div class="head">
              <span class="badge">{{ scopeName(g.scope) }}</span>
              <span class="name" :title="g.label">{{ g.label }}</span>
            </div>
            <span class="muted">
              <template v-if="grantState(g, now) === 'revoked'">{{ t('agent.revokedAt', { time: formatTime(g.revokedAt ?? '') }) }}</template>
              <template v-else-if="grantState(g, now) === 'expired'">{{ t('agent.expiredAt', { time: formatTime(g.connectionExpiresAt ?? g.expiresAt) }) }}</template>
              <template v-else-if="g.kind === 'oauth'">{{ grantKindLabel(g.kind) }} · {{ t('agent.expiresAt', { time: formatDate(g.connectionExpiresAt ?? g.expiresAt) }) }}</template>
              <template v-else>{{ grantKindLabel(g.kind) }} · {{ t('agent.expiresAt', { time: formatTime(g.expiresAt) }) }}</template>
              · {{ g.lastUsedAt ? t('agent.lastUsed', { time: formatTime(g.lastUsedAt) }) : t('agent.neverUsed') }}
            </span>
            <div v-if="grantState(g, now) === 'active'" class="revoke">
              <template v-if="revoking === g.id">
                <span>{{ t('agent.revokeWarn') }}</span>
                <div class="actions">
                  <button class="btn" :disabled="revokeBusy" data-testid="revoke-confirm" @click="revoke(g.id)">{{ t('agent.revokeConfirm') }}</button>
                  <button class="btn ghost" @click="revoking = null">{{ t('agent.cancel') }}</button>
                </div>
              </template>
              <button v-else class="link" data-testid="revoke" @click="revoking = g.id">{{ t('agent.revoke') }}</button>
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
.connect { border-top: 3px dashed var(--slot-line); margin-top: 12px; }
.copy-row { display: flex; gap: 10px; align-items: center; }
.cmd { flex: 1; min-width: 0; padding: 6px 8px; user-select: all; }
.advanced { border-top: 3px dashed var(--slot-line); margin-top: 12px; padding-top: 8px; }
.advanced summary { cursor: pointer; }
.advanced > .create, .advanced > .token-box { border-top: 0; margin-top: 0; }
.create, .token-box, .grants { border-top: 3px dashed var(--slot-line); margin-top: 12px; }
.radio { display: flex; gap: 6px; align-items: baseline; margin: 4px 0; }
.radio input { width: auto; margin: 0; box-shadow: none; }
.warn { color: var(--bad); }
.token-row { display: flex; gap: 10px; align-items: center; }
.token { flex: 1; min-width: 0; margin-top: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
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
