<script setup lang="ts">
import { type ComponentPublicInstance, computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import {
  type Action,
  ApiError,
  type Building,
  type Icon,
  type Island,
  type IslandEvent,
  type Kind,
  type Me,
  type Preview,
  type Proposal,
  type BuyResult,
  type InventoryItem,
  type Summary,
  eventsSince,
  api,
  newKey,
  textLength,
} from '../api'
import { paintBuilding } from '../buildingArt'
import { CONTRIB_ICONS, bylineOf } from '../contrib'
import { describeEvent, findSoldSeq, historyRows, kindName, replayNodes } from '../events'
import { fullLabel, iconLabel, infoSignFor, bylineText } from '../labels'
import { artifactDrafts, describeAction, formatName, proposalBuildings, proposalErrorText, unexpired } from '../proposals'
import type { ArtifactState } from '../api'
import { ArtifactFeed, FORMAT_ICON, artifactSigns, exhibitSite } from '../artifacts'
import ArtifactDialog from './ArtifactDialog.vue'
import { type RehearsalStep, rehearse } from '../rehearsal'
import { ICON_URL, SPRITE_KINDS, spriteUrl } from '../sprites'
import type { AuthNotice } from '../auth'
import AccountPanel from './AccountPanel.vue'
import DesignPanel from './DesignPanel.vue'
import { previewDesign } from '../design'
import { builtWonders, ghostWonders, wonderAt } from '../wonders'
import EconomyPanel from './EconomyPanel.vue'
import { useEconomy } from '../economy'
import AgentPanel from './AgentPanel.vue'
import BuildingInfoSign from './BuildingInfoSign.vue'
import WonderCard from './WonderCard.vue'
import BuyDialog from './BuyDialog.vue'
import InventoryPanel from './InventoryPanel.vue'
import GuestbookPanel from './GuestbookPanel.vue'
import IslandMap from './IslandMap.vue'
import ProposalCard from './ProposalCard.vue'
import ReplayBar from './ReplayBar.vue'
import SummaryCard from './SummaryCard.vue'
import WorldMapOverlay from './WorldMapOverlay.vue'
import { VersionTracker, connectStream } from '../stream'
import { shouldOpenSummary } from '../summary'
import { t } from '../i18n'
import type { MessageKey } from '../locales'

const props = defineProps<{
  me: Me
  islandId: number
  /** 本服是否启用 GitHub 登录。 */
  github: boolean
  /** 登录 / 绑定回调带回的结果提示，显示一次。 */
  flash: AuthNotice | null
}>()
const emit = defineEmits<{ navigate: [islandId: number]; refreshMe: [] }>()

const island = ref<Island | null>(null)
const events = ref<IslandEvent[]>([])
type Panel = 'design' | 'economy' | 'build' | 'history' | 'bag' | 'guestbook' | 'ai' | 'studio'
/** 全屏大世界地图是否打开。 */
const worldOpen = ref(false)
const panel = ref<Panel>('build')
// 窄屏默认收起抽屉，点工具栏再展开
const drawerOpen = ref(!window.matchMedia('(max-width: 860px)').matches)
const loadError = ref('')

// 建造计划
const tool = ref<Kind | null>(null)
const shopName = ref('')
const draft = ref<Action[]>([])
const draftKey = ref(newKey())
const preview = ref<Preview | null>(null)
const previewError = ref<ApiError | null>(null)
const busy = ref(false)
const notice = ref('')

// 上架表单
const ICONS: { value: Icon; label: MessageKey }[] = [
  { value: 'coffee', label: 'island.iconCoffee' },
  { value: 'tea', label: 'island.iconTea' },
  { value: 'cake', label: 'island.iconCake' },
  { value: 'bread', label: 'island.iconBread' },
  { value: 'flower', label: 'island.iconFlower' },
  { value: 'gift', label: 'island.iconGift' },
  { value: 'apple', label: 'island.iconApple' },
  { value: 'pumpkin', label: 'island.iconPumpkin' },
  { value: 'cherries', label: 'island.iconCherries' },
  { value: 'mushroom', label: 'island.iconMushroom' },
  { value: 'croissant', label: 'island.iconCroissant' },
  { value: 'donut', label: 'island.iconDonut' },
  { value: 'cookie', label: 'island.iconCookie' },
  { value: 'pancakes', label: 'island.iconPancakes' },
  { value: 'honey', label: 'island.iconHoney' },
  { value: 'jam', label: 'island.iconJam' },
  { value: 'milk', label: 'island.iconMilk' },
  { value: 'juice', label: 'island.iconJuice' },
  { value: 'lantern', label: 'island.iconLantern' },
  { value: 'letter', label: 'island.iconLetter' },
  { value: 'book', label: 'island.iconBook' },
  { value: 'sprout', label: 'island.iconSprout' },
]
/** 图标选择：内置图标，加上未下架的贡献图标（带署名）。 */
const iconChoices = computed(() => [
  ...ICONS.map((i) => ({ value: i.value as Icon, label: t(i.label), byline: null as string | null })),
  ...CONTRIB_ICONS.filter((a) => !a.retired).map((a) => {
    const value: Icon = `c-${a.id}`
    return { value, label: iconLabel(value), byline: bylineOf(value, 'icon') }
  }),
])
const product = ref({ name: '', description: '', icon: 'coffee' as Icon, price: 5, stock: 5 })

const SHOP_REF = 'shop1'

// 店铺卡：访客购买、店主补货 / 调价 / 演练
const buyOpen = ref(false)
const restockQty = ref(5)
const newPrice = ref(5)
const rehearsal = ref<RehearsalStep[] | null>(null)
const rehearsalStep = ref(0)
/** 背包面板的刷新计数：买到东西后加一。 */
const bagRefresh = ref(0)

// 每日委托：键保留到成功，网络中断可用同一键再点
const dailyKey = ref(newKey())
const dailyBusy = ref(false)

// 回放：只读快照，地图与店铺卡都显示它；回放中隐藏一切写操作
const replaySeq = ref<number | null>(null)
const replayIsland = ref<Island | null>(null)
const replayError = ref('')
const replaying = computed(() => replaySeq.value !== null)

// 手记编辑：正在给哪条事件写；键保留到成功，改了文字就换新键
const noteFor = ref<number | null>(null)
const noteText = ref('')
const noteKey = ref(newKey())
const noteBusy = ref(false)
const noteError = ref('')
const NOTE_MAX = 280

/** 签名簿刷新计数：收到本岛实时通知或断线重连后加一。 */
const guestbookRefresh = ref(0)

// 纪念品回访：要定位的成交编号、高亮的岛史序号
const focusPurchase = ref<number | null>(null)
const highlightSeq = ref<number | null>(null)
const drawerEl = ref<HTMLElement>()

// 离线摘要
const summary = ref<Summary | null>(null)

// AI：「连接 AI」框与待确认的提案。到期的提案按本地时钟隐藏（服务端确认时也会拒绝）。
const agentOpen = ref(false)
const accountOpen = ref(false)

// 登录 / 绑定回调的结果：进岛后在提示条里显示一次
watch(
  () => props.flash,
  (f) => {
    if (f) notice.value = f.text
  },
  { immediate: true },
)
const proposals = ref<Proposal[]>([])
const nowMs = ref(Date.now())
let proposalGen = 0

/** 各岛已持有的版本：挡住乱序到达的旧通知。 */
const versions = new VersionTracker()

// 岛上作品：当前展品（只认最新一次、属于当前岛、版本不倒退的读取结果）与作品卡
const artifactState = ref<ArtifactState | null>(null)
const artifactIsland = ref<number | null>(null)
const artifactError = ref('')
const artifactFeed = new ArtifactFeed()
/** 打开的作品卡：公开版，或某份草稿（提案编号）。 */
const card = ref<{ mode: 'public' } | { mode: 'draft'; id: number } | null>(null)
const cardBusy = ref(false)
const cardError = ref('')
const withdrawAsk = ref(false)
const withdrawBusy = ref(false)

/** events 属于哪座岛（增量读取只能接在同一座岛的岛史后面）。 */
const eventsIsland = ref<number | null>(null)
/** 每次 load 加一；读完时已不是最新一次的结果直接丢弃。 */
let loadGen = 0

/**
 * 读岛屿与岛史。full（默认）重读整部岛史；incremental 只读已有最后一条之后的并追加，
 * 用于实时通知。读到页数上限时提示。
 */
async function load(mode: 'full' | 'incremental' = 'full') {
  loadError.value = ''
  const id = props.islandId
  const gen = ++loadGen
  const base = mode === 'incremental' && eventsIsland.value === id ? events.value : []
  const after = base.length ? base[base.length - 1].seq : 0
  try {
    const [i, e] = await Promise.all([api.island(id), eventsSince(id, after)])
    // 读的过程中换了岛或有更新的读取：丢弃旧结果
    if (gen !== loadGen || id !== props.islandId) return
    island.value = i
    events.value = after ? [...base, ...e.events.filter((x) => x.seq > after)] : e.events
    eventsIsland.value = id
    versions.hold(i.id, i.version)
    if (e.truncated) notice.value = t('island.historyTruncated', { n: events.value[events.value.length - 1]?.seq ?? 0 })
    // 岛变了（搬迁、拆除工作室等）都可能影响展位：跟着重读作品
    void loadArtifact()
  } catch (e) {
    if (gen === loadGen) loadError.value = e instanceof ApiError ? e.message : t('common.loadFailed')
    return
  }
  await locateFocus()
}

/** 读当前岛的作品；迟到或已切岛的结果丢弃。 */
async function loadArtifact() {
  const id = props.islandId
  const gen = artifactFeed.begin()
  try {
    const s = await api.artifact(id)
    if (!artifactFeed.accept(gen, id, props.islandId, s)) return
    artifactState.value = s
    artifactIsland.value = id
    artifactError.value = ''
  } catch {
    if (artifactFeed.isCurrent(gen) && id === props.islandId) artifactError.value = t('artifacts.loadFailed')
  }
}

/** 当前岛的展品（换岛后旧岛的数据不再显示）。 */
const artifact = computed(() => (artifactIsland.value === props.islandId ? artifactState.value?.artifact ?? null : null))
const artifactRevision = computed(() => (artifactIsland.value === props.islandId ? artifactState.value?.revision ?? null : null))

/** 打开公开作品卡：同时重读一次，已撤展的旧入口会显示「作品已撤展」。 */
function openArtifact() {
  if (replaying.value) return
  cardError.value = ''
  card.value = { mode: 'public' }
  void loadArtifact()
}

/** 打开草稿作品卡：默认最新的一份。 */
function openDraft(id?: number) {
  if (replaying.value) return
  const d = id != null ? drafts.value.find((p) => p.id === id) : drafts.value[0]
  if (!d) return
  cardError.value = ''
  card.value = { mode: 'draft', id: d.id }
}

function onMapArtifact(draft: boolean) {
  if (draft) openDraft()
  else openArtifact()
}

function closeCard() {
  card.value = null
  cardError.value = ''
}

/** 在作品卡里发布 / 退回草稿：走与方案卡相同的确认、拒绝接口。 */
async function decideDraft(p: Proposal, action: 'publish' | 'reject') {
  if (cardBusy.value || p.kind !== 'artifact') return
  cardBusy.value = true
  cardError.value = ''
  try {
    if (action === 'publish') {
      await api.confirmProposal(p.id, p.digest)
      closeCard()
      onProposalSettled(true, t('proposals.artifactPublished', { title: p.payload.title }), p)
    } else {
      await api.rejectProposal(p.id)
      closeCard()
      onProposalSettled(true, t('proposals.rejected'), p)
    }
  } catch (e) {
    const text =
      e instanceof ApiError ? proposalErrorText(e.code, e.message) : action === 'publish' ? t('proposals.netConfirm') : t('proposals.netReject')
    cardError.value = text
    onProposalSettled(false, text, p)
  } finally {
    cardBusy.value = false
  }
}

/** 撤展：本人会话 + 网页显示的版本；版本对不上说明展品刚变过，重读后再让岛主决定。 */
async function withdraw() {
  const s = artifactState.value
  const id = props.islandId
  if (!s?.artifact || artifactIsland.value !== id || withdrawBusy.value || replaying.value) return
  withdrawBusy.value = true
  const title = s.artifact.title
  try {
    const next = await api.withdrawArtifact(id, s.revision)
    if (artifactFeed.offer(id, props.islandId, next)) {
      artifactState.value = next
      artifactIsland.value = id
    }
    withdrawAsk.value = false
    notice.value = t('artifacts.withdrawDone', { title })
  } catch (e) {
    withdrawAsk.value = false
    notice.value =
      e instanceof ApiError && e.code !== 'NETWORK'
        ? e.status === 409 || e.code === 'STATE_CHANGED'
          ? t('artifacts.withdrawStale')
          : e.message
        : t('artifacts.loadFailed')
    void loadArtifact()
  } finally {
    withdrawBusy.value = false
  }
}

/** 没有工作室：引导去建造（只选好工具，由岛主自己放置并确认，不代扣任何费用）。 */
function buildStudio() {
  panel.value = 'build'
  drawerOpen.value = true
  tool.value = 'studio'
}

/** 购买框用：重读岛屿并返回最新数据。 */
async function reloadIsland(): Promise<Island | null> {
  await load()
  return island.value
}

watch(
  () => props.islandId,
  () => {
    if (panel.value === 'economy' || panel.value === 'design') panel.value = 'build'
    clearDraft()
    tool.value = null
    buyOpen.value = false
    rehearsal.value = null
    exitReplay()
    noteFor.value = null
    highlightSeq.value = null
    summary.value = null
    // 切岛：作废进行中的作品读取，关掉作品卡，不把上一座岛的作品带过来
    artifactFeed.cancel()
    artifactState.value = null
    artifactIsland.value = null
    artifactError.value = ''
    withdrawAsk.value = false
    closeCard()
    void load()
    void checkSummary()
  },
  { immediate: true },
)
// 窄屏抽屉可能收起：计划从空变非空时展开，确保看得到计划和确认按钮
watch(
  () => draft.value.length > 0,
  (has, had) => {
    if (has && !had) drawerOpen.value = true
  },
)

// 调价输入框默认显示当前单价
watch(
  () => island.value?.shop?.listing?.price,
  (p) => {
    if (p != null) newPrice.value = p
  },
  { immediate: true },
)

/** 正在显示的岛：回放中是快照，否则是现在。 */
const view = computed(() => (replaying.value && replayIsland.value) || island.value)
const isOwner = computed(() => island.value?.isOwner ?? false)
/** 可以下命令（不在回放中）。 */
const canWrite = computed(() => !replaying.value)
const economyId = computed(() => canWrite.value && isOwner.value && island.value?.id === props.islandId ? props.islandId : null)
const { data: economy, due, message: receipt, busy: trading, error: tradeError, retry, sync } = useEconomy(economyId, result => {
  if (result.balance !== balance.value) emit('refreshMe')
  if (result.version > (island.value?.version ?? 0)) {
    void load('incremental').then(() => draft.value.length ? runPreview() : undefined)
  }
  if (result.report.income || result.proceeds || result.rounds > 1) {
    const prefix = result.rounds ? t('island.econRounds', { min: result.rounds * 2 }) : t('island.econShipped')
    notice.value = t('island.econNotice', { prefix, income: result.report.income + result.proceeds })
  }
})
const listing = computed(() => island.value?.shop?.listing ?? null)
const nodes = computed(() => replayNodes(events.value))
const rows = computed(() => historyRows(events.value))
const replayLabel = computed(() => nodes.value.find((n) => n.seq === replaySeq.value)?.label ?? null)
/** 回放快照里的建筑清单。 */
const replayBuildings = computed(() => {
  const counts = new Map<Kind, number>()
  for (const b of view.value?.buildings ?? []) counts.set(b.kind, (counts.get(b.kind) ?? 0) + 1)
  return [...counts].map(([k, n]) => `${kindName(k)} ${n}`).join(' · ') || t('island.noBuildings')
})
const dailyClaimable = computed(() => props.me.member?.dailyClaimable ?? false)
/** 计划里只有补货 / 调价时，确认按钮不叫「确认建造」。 */
const confirmLabel = computed(() =>
  draft.value.every((a) => a.type === 'restock' || a.type === 'set_price') ? t('island.confirmEdit') : t('island.confirmBuild'),
)
const balance = computed(() => props.me.member?.balance ?? 0)
const hasShop = computed(() => !!island.value?.shop || draft.value.some((a) => a.type === 'build' && a.kind === 'shop'))
const hasListing = computed(() => !!island.value?.shop?.listing || draft.value.some((a) => a.type === 'list'))

const draftBuildings = computed<Building[]>(() =>
  draft.value.flatMap((a) => (a.type === 'build' ? [{ kind: a.kind, x: a.x, y: a.y, name: a.name ?? null }] : [])),
)

/** 还没到期的待确认提案。 */
const pending = computed(() => unexpired(proposals.value, nowMs.value))
/** 本岛待确认的作品草稿（只有本人看得到自己的提案；最新的在前）。 */
const drafts = computed(() => (isOwner.value ? artifactDrafts(pending.value, island.value?.id ?? null) : []))
/** 作品卡里显示的草稿；被处理或过期后自动关卡。 */
const cardDraft = computed(() => {
  const c = card.value
  return c?.mode === 'draft' ? drafts.value.find((p) => p.id === c.id) ?? null : null
})
watch(cardDraft, (d) => {
  if (!d && card.value?.mode === 'draft' && !cardBusy.value) closeCard()
})
/** 展位所在的工作室（按 y、x 升序第一栋）。 */
const studioSite = computed(() => (island.value ? exhibitSite(island.value.buildings) : null))

/** 打开「AI 提的方案」面板时，本岛提案要建的建筑和奇观在地图上半透明预览。 */
const previewing = computed(() => drawerOpen.value && panel.value === 'ai')
const proposalPreview = computed<Building[]>(() =>
  previewing.value ? proposalBuildings(pending.value, island.value?.id ?? null) : [],
)
/** 奇观不走 draft（那会让居民重新出生）；回放里不画。 */
const wonderPreview = computed(() =>
  previewing.value && !replaying.value ? ghostWonders(pending.value, island.value?.id ?? null) : [],
)

const errorTile = computed(() => {
  const i = previewError.value?.index
  const a = i == null ? undefined : draft.value[i]
  return a?.type === 'build' ? { x: a.x, y: a.y } : null
})

const designer = ref<InstanceType<typeof DesignPanel>>()
function refreshDesign(message?: string) {
  if (message) notice.value = message
  emit('refreshMe')
  void load()
}

const sceneView = computed(() => {
  const design = view.value ? previewDesign(view.value, designer.value?.edit) : { buildings: [] as Building[], terrain: [] as string[] }
  return {
    replaying: replaying.value,
    npcSaleSeq: replaying.value ? 0 : events.value.reduce((seq, e) => e.payload.type === 'npc_sale' ? e.seq : seq, 0),
    inStock: (view.value?.shop?.listing?.stock ?? 0) > 0,
    ...design,
    wonders: view.value ? [...builtWonders(view.value), ...wonderPreview.value] : [],
    // 作品牌：回放中不显示；跟随（改造预览中的）当前展位
    artifacts: artifactSigns({
      buildings: design.buildings,
      artifact: artifact.value,
      drafts: drafts.value.map((p) => ({ x: p.preview.x, y: p.preview.y, format: p.payload.format, title: p.payload.title })),
      replaying: replaying.value,
    }),
    designing: designer.value?.mode,
    selected: designer.value?.source,
    draft: replaying.value ? [] : [...draftBuildings.value, ...proposalPreview.value],
    tool: isOwner.value && canWrite.value ? tool.value : null,
    errorTile: replaying.value ? null : errorTile.value,
    islandId: view.value?.id ?? null,
  }
})

function price(kind: Kind): number {
  return island.value?.prices[kind] ?? 0
}

function clearDraft() {
  draft.value = []
  preview.value = null
  previewError.value = null
  draftKey.value = newKey()
}

async function changeDraft(next: Action[]) {
  draft.value = next
  draftKey.value = newKey()
  notice.value = ''
  await runPreview()
}

async function runPreview() {
  preview.value = null
  previewError.value = null
  if (!draft.value.length || !island.value) return
  try {
    preview.value = await api.preview(island.value.id, draft.value)
  } catch (e) {
    if (e instanceof ApiError) previewError.value = e
    else throw e
  }
}

/** 点中的奇观或贡献装饰：显示信息牌。建造或改造时点地块是放置，内置建筑与未收录的不弹。 */
const inspectedAt = ref<{ x: number; y: number } | null>(null)
/** 点中格子上的奇观；它的信息牌优先于建筑的。 */
const inspectedWonder = computed(() => {
  const at = inspectedAt.value
  return (at && wonderAt(view.value?.wonders ?? [], at.x, at.y)) || null
})
const inspected = computed(() => {
  const at = inspectedWonder.value ? null : inspectedAt.value
  const b = at && view.value?.buildings.find((b) => b.x === at.x && b.y === at.y)
  return b && infoSignFor(b.kind) ? b : null
})
watch(() => props.islandId, () => (inspectedAt.value = null))

const wonderBusy = ref(false)
/** 当前这张牌上举报成功的奇观；牌关掉或换一件就清掉。 */
const reportedWonder = ref<number | null>(null)
watch(() => inspectedWonder.value?.id, () => (reportedWonder.value = null))

function wonderFailure(e: unknown, network: string) {
  notice.value = e instanceof ApiError && e.code !== 'NETWORK' ? e.message : network
}

async function removeWonder(wonderId: number) {
  const id = island.value?.id
  if (id == null || wonderBusy.value) return
  wonderBusy.value = true
  notice.value = ''
  try {
    await api.removeWonder(id, wonderId)
  } catch (e) {
    // 找不到说明已经拆掉了（比如上次其实成功、回包丢了）：按成功处理
    if (!(e instanceof ApiError && e.code === 'WONDER_NOT_FOUND')) return wonderFailure(e, t('wonders.removeNetwork'))
  } finally {
    wonderBusy.value = false
  }
  if (id !== props.islandId) return
  if (inspectedWonder.value?.id === wonderId) inspectedAt.value = null
  await load()
}

async function reportWonder(wonderId: number) {
  if (wonderBusy.value) return
  wonderBusy.value = true
  notice.value = ''
  try {
    await api.reportWonder(wonderId)
    if (inspectedWonder.value?.id === wonderId) reportedWonder.value = wonderId
  } catch (e) {
    wonderFailure(e, t('wonders.reportNetwork'))
  } finally {
    wonderBusy.value = false
  }
}

function onTile(x: number, y: number) {
  if (!tool.value && !designer.value) inspectedAt.value = { x, y }
  if (!isOwner.value || !canWrite.value) return
  if (designer.value) return designer.value.tile(x, y)
  if (!tool.value) return
  // 方案面板打开时地图上是 AI 的预览，不接受玩家放置
  if (drawerOpen.value && panel.value === 'ai') return
  if (tool.value === 'shop' && !shopName.value.trim()) {
    notice.value = t('island.shopNameFirst')
    return
  }
  const action: Action =
    tool.value === 'shop'
      ? { type: 'build', kind: 'shop', x, y, name: shopName.value.trim(), ref: SHOP_REF }
      : { type: 'build', kind: tool.value, x, y }
  void changeDraft([...draft.value, action])
}

function addListing() {
  const draftShop = draft.value.some((a) => a.type === 'build' && a.kind === 'shop')
  const p = product.value
  void changeDraft([
    ...draft.value,
    {
      type: 'list',
      shopRef: draftShop ? SHOP_REF : undefined,
      name: p.name.trim(),
      description: p.description.trim(),
      icon: p.icon,
      price: Number(p.price),
      stock: Number(p.stock),
    },
  ])
}

function removeAction(i: number) {
  void changeDraft(draft.value.filter((_, j) => j !== i))
}

async function confirm() {
  if (!island.value || !preview.value) return
  busy.value = true
  try {
    await api.apply(draftKey.value, island.value.id, preview.value.expectedVersion, draft.value)
    notice.value = t('island.done', { n: preview.value.spent })
    clearDraft()
    tool.value = null
    emit('refreshMe')
    await load()
  } catch (e) {
    if (e instanceof ApiError && e.code === 'STATE_CHANGED') {
      notice.value = e.message
      await load()
      await runPreview()
    } else if (e instanceof ApiError) {
      previewError.value = e
    } else {
      notice.value = t('island.confirmNetwork')
    }
  } finally {
    busy.value = false
  }
}

/** 店主补货 / 调价：加入计划，走与建造相同的预览 → 确认。 */
function addShopAction(a: Action) {
  panel.value = 'build'
  drawerOpen.value = true
  void changeDraft([...draft.value, a])
}

function onBought(_result: BuyResult, name: string) {
  buyOpen.value = false
  notice.value = t('island.bought', { name })
  // 余额、库存都以服务端为准：重读 /me、岛屿和背包，不用返回值改本地数字
  refreshAfterBuy()
}

/** 成交后，或网络中断后关框（购买可能已成交）：重读 /me、岛屿和背包。 */
function refreshAfterBuy() {
  emit('refreshMe')
  bagRefresh.value++
  void load()
}

async function claimDaily() {
  if (dailyBusy.value) return
  dailyBusy.value = true
  try {
    await api.claimDaily(dailyKey.value)
    dailyKey.value = newKey()
    notice.value = t('island.dailyClaimed')
    emit('refreshMe')
  } catch (e) {
    if (e instanceof ApiError && e.code !== 'NETWORK') {
      notice.value = e.message
      dailyKey.value = newKey()
      emit('refreshMe')
    } else {
      notice.value = t('island.dailyNetwork')
    }
  } finally {
    dailyBusy.value = false
  }
}

/** 演练只在浏览器里展示 rehearse 的步骤，不发任何请求。 */
function startRehearsal() {
  if (!listing.value) return
  rehearsal.value = rehearse(listing.value, island.value?.shop?.name)
  rehearsalStep.value = 0
}

function nextRehearsalStep() {
  if (!rehearsal.value) return
  if (rehearsalStep.value + 1 < rehearsal.value.length) rehearsalStep.value++
  else rehearsal.value = null
}

/** 工具栏切换面板；再点一次当前面板则收起抽屉。 */
function openPanel(p: Panel) {
  drawerOpen.value = !(drawerOpen.value && panel.value === p)
  panel.value = p
  if (p === 'design') {
    tool.value = null
    notice.value = ''
    refreshDesign()
  }
  if (p === 'history' && drawerOpen.value) void load()
  if (p === 'studio' && drawerOpen.value) {
    withdrawAsk.value = false
    void loadArtifact()
  }
  if (p === 'economy' && drawerOpen.value) void sync()
}

/** 进入回放：读第 seq 条之后的只读快照。 */
async function enterReplay(seq: number) {
  replayError.value = ''
  const id = props.islandId
  try {
    const r = await api.islandAt(id, seq)
    if (id !== props.islandId) return
    replayIsland.value = r
    replaySeq.value = seq
    if (panel.value === 'economy' || panel.value === 'design') panel.value = 'build'
    clearDraft()
    tool.value = null
    buyOpen.value = false
    rehearsal.value = null
    noteFor.value = null
    // 回放让出地图输入，也不把今天的作品带进过去
    closeCard()
    withdrawAsk.value = false
    if (panel.value === 'build') panel.value = 'history'
  } catch (e) {
    replayError.value =
      e instanceof ApiError && e.code === 'SEQ_OUT_OF_RANGE' ? t('island.noSuchPoint') : e instanceof ApiError ? e.message : t('island.replayFailed')
  }
}

function exitReplay() {
  replaySeq.value = null
  replayIsland.value = null
  replayError.value = ''
}

function onPickNode(value: string) {
  if (value === '') exitReplay()
  else void enterReplay(Number(value))
}

function openNote(seq: number) {
  noteFor.value = noteFor.value === seq ? null : seq
  noteText.value = ''
  noteError.value = ''
}

watch(noteText, () => {
  noteKey.value = newKey()
  noteError.value = ''
})

async function saveNote() {
  const about = noteFor.value
  const n = textLength(noteText.value)
  if (about === null || !island.value || n < 1 || n > NOTE_MAX || noteBusy.value) return
  noteBusy.value = true
  noteError.value = ''
  try {
    await api.writeNote(noteKey.value, island.value.id, about, noteText.value)
    noteFor.value = null
    noteText.value = ''
    notice.value = t('island.noteSaved')
    await load()
  } catch (e) {
    if (e instanceof ApiError) {
      noteError.value = e.message
      noteKey.value = newKey()
    } else {
      noteError.value = t('island.noteNetwork')
    }
  } finally {
    noteBusy.value = false
  }
}

/** 背包纪念品：去卖家的岛，打开岛史，定位那笔成交。 */
function visitSouvenir(item: InventoryItem) {
  focusPurchase.value = item.purchaseId
  highlightSeq.value = null
  panel.value = 'history'
  drawerOpen.value = true
  if (item.sellerIslandId === props.islandId) {
    exitReplay()
    void load()
  } else {
    emit('navigate', item.sellerIslandId)
  }
}

/** 岛史读到后：若有待定位的成交，高亮并滚动到它。 */
async function locateFocus() {
  const purchaseId = focusPurchase.value
  if (purchaseId === null) return
  focusPurchase.value = null
  const seq = findSoldSeq(events.value, purchaseId)
  if (seq === null) {
    notice.value = t('island.saleNotFound')
    return
  }
  highlightSeq.value = seq
  panel.value = 'history'
  drawerOpen.value = true
  await nextTick()
  drawerEl.value?.querySelector(`[data-seq="${seq}"]`)?.scrollIntoView({ block: 'center' })
}

/** 进入自己的岛时：有别人留下的未读动静、或有没看过的贡献奖励，就显示摘要。 */
async function checkSummary() {
  const own = props.me.member?.islandId
  if (own == null || props.islandId !== own) return
  try {
    const s = await api.summary()
    if (props.islandId !== own || s.islandId !== own) return
    if (shouldOpenSummary(s)) summary.value = s
  } catch {
    // 摘要读不到不打扰玩家
  }
}

/** 关闭摘要即标记读到摘要时的最新一条，连同摘要里列出的贡献奖励。 */
async function closeSummary() {
  const s = summary.value
  summary.value = null
  if (s?.islandId == null) return
  try {
    await api.markRead(s.islandId, s.currentSeq, s.awardCursor)
  } catch {
    // 没记上下次再显示一次，无害
  }
}

/** 读待确认的提案；读的过程中又有更新的读取则丢弃旧结果。 */
async function loadProposals() {
  const gen = ++proposalGen
  try {
    const items = (await api.pendingProposals()).items
    if (gen !== proposalGen) return
    proposals.value = items
    nowMs.value = Date.now()
  } catch {
    // 读不到不打扰玩家；下次通知或重连时再读
  }
}

/** 打开「AI 提的方案」面板（已打开则保持）。 */
function openProposals() {
  // 预览的建筑与玩家自己的放置互不干扰：打开方案面板时收起建造工具
  tool.value = null
  panel.value = 'ai'
  drawerOpen.value = true
}

/** 提案的手记写给哪条岛史：本岛岛史里找得到就给出说明。 */
function aboutSeq(islandId: number, seq: number): string | null {
  if (islandId !== props.islandId || eventsIsland.value !== islandId) return null
  const e = events.value.find((x) => x.seq === seq)
  return e ? describeEvent(e.payload) : null
}

/** 确认 / 拒绝结束：无论成败都以服务端为准重读提案、余额、岛屿（购买还有背包）。 */
function onProposalSettled(ok: boolean, text: string, p: Proposal) {
  notice.value = text
  void loadProposals()
  emit('refreshMe')
  if (p.kind === 'buy') bagRefresh.value++
  if (p.kind === 'artifact') void loadArtifact()
  void load().then(() => (draft.value.length ? runPreview() : undefined))
  if (!ok) drawerOpen.value = true
}

function onProposalChanged(_id: number, status: string) {
  if (status === 'pending') notice.value = t('island.newProposal')
  void loadProposals()
  // 作品提案确认后展品可能变了（通知不带正文，重读为准）
  if (status === 'confirmed' && props.islandId === props.me.member?.islandId) void loadArtifact()
}

// 实时通知：只重读，不在本地累加任何数值
function onIslandChanged(islandId: number, version: number) {
  // 自己岛的通知总是重读 /me：版本可能已被别的读取越过，但余额仍可能没更新
  if (islandId === props.me.member?.islandId) emit('refreshMe')
  // 展位版本独立于岛版本：本岛的任何通知都重读作品（迟到的旧结果会被丢弃）
  if (islandId === props.islandId) void loadArtifact()
  if (!versions.accept(islandId, version)) return
  if (islandId === props.islandId) {
    guestbookRefresh.value++
    void load('incremental').then(() => (draft.value.length ? runPreview() : undefined))
  }
}

function onResync() {
  void loadProposals()
  guestbookRefresh.value++
  bagRefresh.value++
  emit('refreshMe')
  void load().then(() => (draft.value.length ? runPreview() : undefined))
}

let closeStream: (() => void) | null = null
let clock: number | undefined
onMounted(() => {
  closeStream = connectStream({ onIsland: onIslandChanged, onResync, onProposal: onProposalChanged })
  void loadProposals()
  // 倒计时：每秒走一格
  clock = window.setInterval(() => (nowMs.value = Date.now()), 1000)
})
onBeforeUnmount(() => {
  closeStream?.()
  window.clearInterval(clock)
})

function goHome() {
  if (!props.me.member) return
  emit('navigate', props.me.member.islandId)
  panel.value = 'build'
}

const BUILD_KINDS: Kind[] = SPRITE_KINDS
/** 贴图加载失败的种类，回退到 Canvas 代码绘制 */
const failedKinds = reactive(new Set<Kind>())

/** 用 Canvas 2D 画建造格子里的建筑小图（与地图共用 paintBuilding）。 */
function paintIcon(el: Element | ComponentPublicInstance | null, kind: Kind) {
  if (!(el instanceof HTMLCanvasElement)) return
  const ctx = el.getContext('2d')
  if (!ctx) return
  ctx.clearRect(0, 0, el.width, el.height)
  paintBuilding(
    {
      fill: (c, a) => {
        ctx.fillStyle = `#${c.toString(16).padStart(6, '0')}`
        ctx.globalAlpha = a
      },
      rect: (x, y, w, h) => ctx.fillRect(x, y, w, h),
    },
    kind,
    16,
    36,
  )
}

const visitLink = computed(() => `${location.origin}/island/${props.islandId}`)
async function copyLink() {
  await navigator.clipboard.writeText(visitLink.value)
  notice.value = t('island.linkCopied')
}
</script>

<template>
  <div class="game">
    <section class="stage">
      <IslandMap v-if="view" :view="sceneView" @tile="onTile" @artifact="onMapArtifact" />
    </section>

    <!-- 顶栏：标题占用余额框之外的实际剩余宽度 -->
    <div class="hud-top">
      <button
        class="pixel-box hud-title"
        :aria-label="t('island.accountLabel', { name: me.player.nickname })"
        :title="t('island.account')"
        data-testid="open-account"
        @click="accountOpen = true"
      >
        <span class="owner">{{ view ? view.townName ?? t('island.islandOf', { name: view.owner.nickname }) : t('common.loading') }}</span>
        <span v-if="island && !isOwner" class="tag">{{ t('island.visitor') }}</span>
        <small>{{ t('island.worldDay', { n: me.worldDay }) }} · <span class="me">👤 {{ me.player.nickname }}</span></small>
      </button>
      <div class="pixel-box hud-coins" :title="t('island.balanceOf', { name: me.player.nickname })">
        <span class="coin" /><b data-testid="balance">{{ balance }}</b>
        <button
          v-if="dailyClaimable && canWrite"
          class="btn daily"
          :disabled="dailyBusy"
          :title="t('island.dailyHint')"
          data-testid="claim-daily"
          @click="claimDaily"
        >
          <span class="full">{{ t('island.dailyFull') }}</span><span class="short">{{ t('island.dailyShort') }}</span>
        </button>
        <button
          v-if="pending.length"
          class="btn ai-badge"
          :title="t('island.pendingTitle', { n: pending.length })"
          data-testid="proposals-badge"
          @click="openProposals"
        >
          <span class="full">{{ t('island.aiPlansCount', { n: pending.length }) }}</span><span class="short">AI {{ pending.length }}</span>
        </button>
      </div>
    </div>

    <ReplayBar v-if="replaySeq !== null" class="replay-pos" :seq="replaySeq" :label="replayLabel" @exit="exitReplay" />

    <aside v-if="view && drawerOpen" ref="drawerEl" class="pixel-box drawer">
      <button class="close" :aria-label="t('island.closePanel')" @click="drawerOpen = false">×</button>

      <DesignPanel v-if="panel === 'design' && economyId && island" ref="designer" :island="island" :day="me.worldDay"
        @back="openPanel('build')" @refresh="refreshDesign()" @saved="refreshDesign" />
      <EconomyPanel v-if="panel === 'economy' && economyId" :data="economy" :busy="trading"
        :message="receipt" :error="tradeError" :retry="retry?.sale" :buildings="view.buildings"
        :seconds="Math.max(0, Math.ceil((due - nowMs) / 1000))" @sync="sync" />
      <!-- 店铺卡：访客和回放里一直显示；岛主只在「建造」面板里看到，别的面板把位置让给面板自己的内容 -->
      <div v-if="view.shop && panel !== 'economy' && panel !== 'design' && (panel === 'build' || !isOwner || replaying)" class="shop" :class="{ past: replaying }">
        <h3 class="shop-name" :title="view.shop.name ?? ''">{{ view.shop.name }}</h3>
        <p class="muted">{{ t('island.ownerIs', { name: view.owner.nickname }) }}<template v-if="replaying"> · {{ t('island.atSeq', { n: replaySeq ?? 0 }) }}</template></p>
        <div v-if="view.shop.listing" class="listing">
          <img class="pix" :src="ICON_URL(view.shop.listing.icon)" width="64" height="64" alt="" />
          <p>
            {{ view.shop.listing.name }} · {{ t('island.coins', { n: view.shop.listing.price }) }}<br />
            <span class="muted">{{ t('island.stockLeft', { n: view.shop.listing.stock }) }}</span>
            <template v-if="bylineOf(view.shop.listing.icon, 'icon')"><br /><span class="muted" data-testid="byline">{{ bylineText(bylineOf(view.shop.listing.icon, 'icon') ?? '') }}</span></template>
          </p>
        </div>
        <p v-if="view.shop.listing?.description" class="muted">{{ view.shop.listing.description }}</p>
        <p v-else-if="!view.shop.listing" class="muted">{{ t('island.noListing') }}</p>

        <template v-if="canWrite">
          <div v-if="listing && !isOwner && me.member" class="shop-actions">
            <button v-if="listing.stock > 0" class="btn" data-testid="buy" @click="buyOpen = true">{{ t('island.buyFor', { n: listing.price }) }}</button>
            <button v-else class="btn off" disabled>{{ t('island.soldOut') }}</button>
          </div>

          <template v-if="listing && isOwner">
            <div class="pair tight">
              <label>{{ t('island.restockLabel') }}<input v-model.number="restockQty" type="number" min="1" max="10" /></label>
              <button class="btn ghost" data-testid="restock" @click="addShopAction({ type: 'restock', stock: Number(restockQty) })">{{ t('island.restock') }}</button>
            </div>
            <div class="pair tight">
              <label>{{ t('island.newPriceLabel') }}<input v-model.number="newPrice" type="number" min="1" max="20" /></label>
              <button class="btn ghost" data-testid="set-price" @click="addShopAction({ type: 'set_price', price: Number(newPrice) })">{{ t('island.setPrice') }}</button>
            </div>
            <p class="muted">{{ t('island.shopEditHint') }}</p>
            <div class="shop-actions">
              <button class="btn ghost" data-testid="rehearse" @click="startRehearsal">{{ t('island.rehearse') }}</button>
            </div>
          </template>

          <div v-if="rehearsal" class="rehearsal" data-testid="rehearsal" aria-live="polite">
            <span class="badge">{{ rehearsal[rehearsalStep].label }}</span>
            <span class="muted">{{ t('island.stepOf', { n: rehearsalStep + 1, total: rehearsal.length }) }}</span>
            <p>{{ rehearsal[rehearsalStep].text }}</p>
            <div class="actions">
              <button class="btn" @click="nextRehearsalStep">{{ rehearsalStep + 1 < rehearsal.length ? t('island.next') : t('island.endRehearsal') }}</button>
              <button class="btn ghost" @click="rehearsal = null">{{ t('island.exit') }}</button>
            </div>
          </div>
        </template>

        <button v-if="isOwner" class="link" @click="copyLink">{{ t('island.copyLink') }}</button>
      </div>
      <p v-else-if="replaying" class="shop muted">{{ t('island.noShopAt', { n: replaySeq ?? 0 }) }}</p>

      <p v-if="!view.shop && !isOwner && panel === 'build'" class="muted">{{ t('island.noShopHere') }}</p>

      <p v-if="panel === 'build' && isOwner && !canWrite" class="muted">{{ t('island.replayReadOnly') }}</p>
      <section v-if="panel === 'build' && isOwner && canWrite">
        <h3>{{ t('island.build') }}</h3>
        <button class="btn ghost redesign" :disabled="!!draft.length" @click="openPanel('design')">{{ t('island.redesign') }}</button>
        <p v-if="draft.length" class="muted">{{ t('island.redesignBlocked') }}</p>
        <div class="items">
          <button
            v-for="k in BUILD_KINDS"
            :key="k"
            class="item"
            :class="{ sel: tool === k, contrib: bylineOf(k, 'decor') }"
            :aria-pressed="tool === k"
            :title="fullLabel(kindName(k), bylineOf(k, 'decor'))"
            :aria-label="fullLabel(kindName(k), bylineOf(k, 'decor'), price(k))"
            @click="tool = tool === k ? null : k"
          >
            <img v-if="!failedKinds.has(k)" class="pix" :src="spriteUrl(k)" width="32" height="48" alt="" @error="failedKinds.add(k)" />
            <canvas v-else :ref="(el) => paintIcon(el, k)" width="32" height="48" />
            <template v-if="bylineOf(k, 'decor')">
              <span class="nm">{{ kindName(k) }}</span>
              <span class="line"><span class="pr">{{ price(k) }} ·</span><span class="by muted">{{ bylineOf(k, 'decor') }}</span></span>
            </template>
            <template v-else>{{ kindName(k) }} · {{ price(k) }}</template>
          </button>
        </div>
        <label v-if="tool === 'shop'">
          {{ t('island.shopName') }}
          <input v-model="shopName" maxlength="24" :placeholder="t('island.shopNamePlaceholder')" />
        </label>

        <template v-if="hasShop && !hasListing">
          <h4>{{ t('island.firstProduct') }}</h4>
          <label>{{ t('island.productName') }} <input v-model="product.name" maxlength="24" :placeholder="t('island.productNamePlaceholder')" /></label>
          <label>{{ t('island.tagline') }} <input v-model="product.description" maxlength="80" /></label>
          <div class="field">
            {{ t('island.icon') }}
            <div class="icons" role="group" :aria-label="t('island.icon')">
              <button
                v-for="i in iconChoices"
                :key="i.value"
                type="button"
                class="icon-btn"
                :class="{ sel: product.icon === i.value }"
                :aria-pressed="product.icon === i.value"
                :title="fullLabel(i.label, i.byline)"
                :aria-label="fullLabel(i.label, i.byline)"
                @click="product.icon = i.value"
              >
                <img class="pix" :src="ICON_URL(i.value)" width="32" height="32" alt="" />
                <span class="nm">{{ i.label }}</span>
                <span v-if="i.byline" class="by muted">{{ i.byline }}</span>
              </button>
            </div>
          </div>
          <div class="pair">
            <label>{{ t('island.priceLabel') }}<input v-model.number="product.price" type="number" min="1" max="20" /></label>
            <label>{{ t('island.stockLabel') }}<input v-model.number="product.stock" type="number" min="1" max="10" /></label>
          </div>
          <button class="btn" :disabled="!product.name.trim()" @click="addListing">{{ t('island.addToPlan') }}</button>
        </template>

        <div v-if="draft.length" class="plan" data-testid="plan">
          <div v-for="(a, i) in draft" :key="i" class="row" :class="{ bad: previewError?.index === i }">
            <span class="what">{{ describeAction(a) }}</span>
            <span>{{ preview ? preview.costs[i] : '' }}</span>
            <button class="remove" :aria-label="t('island.removeItem', { n: i + 1 })" @click="removeAction(i)">×</button>
          </div>
          <div v-if="preview" class="row total">
            <span>{{ t('island.total', { n: preview.spent }) }}</span><span>{{ t('island.left') }} <span data-testid="balance-after">{{ preview.balanceAfter }}</span></span>
          </div>
          <p v-if="previewError" class="error" data-testid="preview-error">
            {{ previewError.index != null ? t('island.itemPrefix', { n: previewError.index + 1 }) : '' }}{{ previewError.message }}
          </p>
          <div class="actions">
            <button class="btn" :disabled="!preview || busy" @click="confirm">{{ confirmLabel }}</button>
            <button class="btn ghost" @click="clearDraft">{{ t('island.clear') }}</button>
          </div>
        </div>
      </section>

      <section v-if="panel === 'ai'" data-testid="proposals">
        <h3>{{ t('island.aiPlans') }}</h3>
        <p v-if="!pending.length" class="muted">
          {{ t('island.noProposals') }}
          <button class="link" @click="agentOpen = true">{{ t('island.connectAiMore') }}</button>
        </p>
        <ProposalCard
          v-for="p in pending"
          :key="p.id"
          :proposal="p"
          :balance="balance"
          :now-ms="nowMs"
          :can-write="canWrite"
          :island-id="islandId"
          :own-island-id="me.member?.islandId ?? null"
          :about="aboutSeq"
          @settled="onProposalSettled"
          @visit="(id) => emit('navigate', id)"
          @preview="(p) => openDraft(p.id)"
        />
      </section>

      <section v-if="panel === 'studio'" data-testid="studio">
        <h3>{{ t('artifacts.studio') }}</h3>
        <p v-if="replaying" class="muted">{{ t('artifacts.replay') }}</p>
        <template v-else>
          <p v-if="artifactError" class="error">{{ artifactError }}</p>
          <div v-if="artifact" class="exhibit" data-testid="studio-exhibit">
            <span class="badge">{{ FORMAT_ICON[artifact.format] }} {{ formatName(artifact.format) }}</span>
            <p class="ex-title">{{ artifact.title }}</p>
            <p class="muted">
              {{ t('artifacts.by', { name: island?.owner.nickname ?? '' }) }}
              <template v-if="artifactRevision !== null"> · {{ t('artifacts.revision', { n: artifactRevision }) }}</template>
            </p>
            <p v-if="artifact.description" class="ex-desc">{{ artifact.description }}</p>
            <div class="shop-actions">
              <button class="btn" :aria-label="t('artifacts.signLabel', { title: artifact.title })" data-testid="artifact-open" @click="openArtifact">
                {{ t('artifacts.open') }}
              </button>
              <button v-if="isOwner && !withdrawAsk" class="btn ghost" data-testid="artifact-withdraw" @click="withdrawAsk = true">
                {{ t('artifacts.withdraw') }}
              </button>
            </div>
            <div v-if="isOwner && withdrawAsk" class="rehearsal" role="alertdialog" aria-live="polite">
              <p>{{ t('artifacts.withdrawAsk') }}</p>
              <div class="actions">
                <button class="btn" :disabled="withdrawBusy" data-testid="artifact-withdraw-confirm" @click="withdraw">{{ t('artifacts.withdrawYes') }}</button>
                <button class="btn ghost" :disabled="withdrawBusy" @click="withdrawAsk = false">{{ t('artifacts.cancel') }}</button>
              </div>
            </div>
          </div>
          <template v-else-if="!studioSite">
            <p class="muted" data-testid="studio-missing">{{ isOwner ? t('artifacts.noStudioOwner') : t('artifacts.noStudio') }}</p>
            <button v-if="isOwner" class="btn ghost" data-testid="studio-build" @click="buildStudio">{{ t('artifacts.goBuild') }}</button>
          </template>
          <p v-else class="muted">{{ t('artifacts.empty') }}</p>

          <template v-if="drafts.length">
            <p class="muted">{{ artifact ? t('artifacts.updatePending') : t('artifacts.drafts', { n: drafts.length }) }}</p>
            <ul class="list">
              <li v-for="d in drafts" :key="d.id">
                <button class="link" data-testid="studio-draft" @click="openDraft(d.id)">{{ t('artifacts.draftOpen', { title: d.payload.title }) }}</button>
                <span class="badge private">{{ t('proposals.artifactOnlyMe') }}</span>
              </li>
            </ul>
          </template>
          <p v-if="isOwner && studioSite" class="muted">{{ t('artifacts.aiGuide') }}</p>
        </template>
      </section>

      <GuestbookPanel
        v-if="panel === 'guestbook' && island"
        :island-id="island.id"
        :is-owner="isOwner"
        :has-shop="!!island.shop"
        :read-only="replaying"
        :refresh="guestbookRefresh"
        @notice="(msg) => (notice = msg)"
      />

      <section v-if="panel === 'history'" data-testid="history">
        <h3>{{ t('island.history') }}</h3>
        <label v-if="nodes.length" class="pick">
          {{ t('island.replayPick') }}
          <select data-testid="replay-pick" :value="replaySeq ?? ''" @change="onPickNode(($event.target as HTMLSelectElement).value)">
            <option value="">{{ t('island.now') }}</option>
            <option v-for="n in nodes" :key="n.seq" :value="n.seq">#{{ n.seq }} {{ n.label }}</option>
          </select>
        </label>
        <p v-if="replayError" class="error">{{ replayError }}</p>
        <p v-if="replaying" class="muted">{{ t('island.replayBuildings', { list: replayBuildings }) }}</p>
        <ol class="list history">
          <li
            v-for="r in rows"
            :key="r.event.seq"
            :data-seq="r.event.seq"
            :class="{ hl: r.event.seq === highlightSeq, later: replaySeq !== null && r.event.seq > replaySeq }"
          >
            <span class="muted">#{{ r.event.seq }} {{ r.event.occurredAt.replace('T', ' ').replace('Z', '') }}</span><br />
            {{ describeEvent(r.event.payload) }}
            <span v-if="r.event.seq === highlightSeq" class="badge mark">{{ t('island.youBought') }}</span>
            <div v-if="r.event.content" class="creation" :class="{ hidden: r.event.content.hidden }">
              <span class="badge">{{ t('island.playerMade') }}</span>{{ r.event.content.kind === 'note' ? t('island.note') : t('island.message') }} · {{ r.event.content.author }}
              <span class="words">{{ r.event.content.text }}</span>
            </div>
            <div v-for="n in r.notes" :key="n.seq" class="creation note" :class="{ hidden: n.content?.hidden }">
              <span class="badge">{{ t('island.playerMade') }}</span>{{ t('island.note') }} · {{ n.content?.author ?? '' }}
              <span class="muted">#{{ n.seq }}</span>
              <span class="words">{{ n.content?.text ?? '' }}</span>
            </div>
            <template v-if="isOwner && canWrite && r.event.payload.type !== 'note_written'">
              <button class="link note-btn" @click="openNote(r.event.seq)">{{ noteFor === r.event.seq ? t('island.cancel') : t('island.writeNote') }}</button>
              <form v-if="noteFor === r.event.seq" class="note-form" @submit.prevent="saveNote">
                <textarea
                  v-model="noteText"
                  rows="3"
                  :maxlength="NOTE_MAX + 20"
                  :placeholder="t('island.notePlaceholder')"
                  data-testid="note-input"
                  @keydown.enter.prevent
                />
                <div class="row">
                  <span class="muted" :class="{ over: textLength(noteText) > NOTE_MAX }">{{ textLength(noteText) }} / {{ NOTE_MAX }}</span>
                  <button class="btn" :disabled="noteBusy || textLength(noteText) < 1 || textLength(noteText) > NOTE_MAX">{{ t('island.saveNote') }}</button>
                </div>
                <p v-if="noteError" class="error">{{ noteError }}</p>
              </form>
            </template>
          </li>
        </ol>
      </section>

      <InventoryPanel v-if="panel === 'bag'" :refresh="bagRefresh" @visit="visitSouvenir" />

    </aside>

    <BuildingInfoSign v-if="inspected" :building="inspected" @close="inspectedAt = null" />
    <WonderCard
      v-if="inspectedWonder && view"
      :key="`${inspectedWonder.id}-${replaying}`"
      :wonder="inspectedWonder"
      :owner-name="view.owner.nickname"
      :is-owner="isOwner"
      :logged-in="!!me.member"
      :replaying="replaying"
      :busy="wonderBusy"
      :reported="reportedWonder === inspectedWonder.id"
      @close="inspectedAt = null"
      @remove="removeWonder(inspectedWonder.id)"
      @report="reportWonder(inspectedWonder.id)"
    />
    <div v-if="loadError" class="pixel-box toast error" :class="{ lifted: replaying }">{{ loadError }}</div>
    <div v-else-if="notice" class="pixel-box toast" :class="{ lifted: replaying }">{{ notice }}</div>
    <div v-else-if="isOwner && tool && canWrite" class="pixel-box toast">{{ t('island.placeHint') }}</div>

    <BuyDialog
      v-if="buyOpen && island && canWrite"
      :island="island"
      :balance="balance"
      :reload="reloadIsland"
      @close="buyOpen = false"
      @bought="onBought"
      @uncertain="refreshAfterBuy"
    />

    <ArtifactDialog
      v-if="card && !replaying && (card.mode === 'public' || cardDraft)"
      :key="card.mode === 'draft' ? `draft-${card.id}` : 'public'"
      :artifact="artifact"
      :revision="artifactRevision"
      :owner-name="island?.owner.nickname ?? ''"
      :draft="card.mode === 'draft' ? cardDraft : null"
      :now-ms="nowMs"
      :can-decide="isOwner && canWrite"
      :busy="cardBusy"
      :error="cardError"
      @close="closeCard"
      @publish="(p) => decideDraft(p, 'publish')"
      @reject="(p) => decideDraft(p, 'reject')"
    />

    <AgentPanel v-if="agentOpen" @close="agentOpen = false" @revoked="loadProposals" />

    <AccountPanel v-if="accountOpen" :me="me" :github="github" @close="accountOpen = false" />

    <SummaryCard v-if="summary" class="summary-pos" :summary="summary" @close="closeSummary" />

    <WorldMapOverlay
      v-if="worldOpen"
      :current-id="view?.id ?? null"
      :my-island-id="me.member?.islandId ?? null"
      @navigate="(id) => emit('navigate', id)"
      @close="worldOpen = false"
    />

    <nav class="pixel-box toolbar">
      <button v-if="isOwner" class="btn on" @click="goHome"><span aria-hidden="true">🏝</span>{{ t('island.myIsland') }}</button>
      <button v-else class="btn ghost" @click="goHome"><span aria-hidden="true">🏠</span>{{ t('island.goHome') }}</button>
      <button class="btn ghost" :class="{ on: worldOpen }" data-testid="open-world" @click="worldOpen = true"><span aria-hidden="true">🗺</span><span class="full">{{ t('island.worldMap') }}</span><span class="short">{{ t('island.map') }}</span></button>
      <button v-if="isOwner && canWrite" class="btn ghost" :class="{ on: drawerOpen && panel === 'build' }" @click="openPanel('build')"><span aria-hidden="true">🔨</span>{{ t('island.build') }}</button>
      <button v-if="economyId" class="btn ghost" :class="{ on: drawerOpen && panel === 'economy' }" data-testid="open-economy" @click="openPanel('economy')"><span aria-hidden="true">📦</span>{{ t('island.economy') }}</button>
      <button
        v-if="isOwner || artifact || drafts.length"
        class="btn ghost"
        :class="{ on: drawerOpen && panel === 'studio' }"
        data-testid="open-studio"
        @click="openPanel('studio')"
      ><span aria-hidden="true">🖼</span>{{ t('artifacts.studio') }}</button>
      <button class="btn ghost" :class="{ on: drawerOpen && panel === 'bag' }" data-testid="open-bag" @click="openPanel('bag')"><span aria-hidden="true">🎒</span>{{ t('island.bag') }}</button>
      <button class="btn ghost" :class="{ on: drawerOpen && panel === 'guestbook' }" data-testid="open-guestbook" @click="openPanel('guestbook')"><span aria-hidden="true">📖</span>{{ t('island.guestbook') }}</button>
      <button class="btn ghost" :class="{ on: drawerOpen && panel === 'history' }" data-testid="open-history" @click="openPanel('history')"><span aria-hidden="true">📜</span>{{ t('island.history') }}</button>
      <button class="btn ghost" :class="{ on: agentOpen }" data-testid="open-agent" @click="agentOpen = true"><span aria-hidden="true">🤖</span><span class="full">{{ t('island.connectAi') }}</span><span class="short">AI</span></button>
    </nav>
  </div>
</template>

<style scoped>
.game { position: fixed; inset: 0; overflow: hidden; }
.stage { position: absolute; inset: 0; background: var(--sea); }
.game > .pixel-box { position: absolute; z-index: 1; }

.hud-top {
  position: absolute; z-index: 1; left: 20px; right: 20px; top: 20px;
  display: flex; justify-content: space-between; align-items: flex-start; gap: 20px; pointer-events: none;
}
.hud-top > * { pointer-events: auto; }
.hud-title { flex: 0 1 auto; min-width: 0; padding: 8px 14px; font-size: 24px; text-align: left; }
.hud-title:hover .me { text-decoration: underline; text-underline-offset: 3px; }
.hud-title .owner { display: inline-block; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; vertical-align: bottom; }
.hud-title small { display: block; font-size: 12px; opacity: .7; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tag { margin-left: 8px; font-size: 12px; padding: 1px 6px; border-radius: var(--r-chip); background: var(--line); color: var(--btn-ink); vertical-align: middle; }
.hud-coins { flex: none; padding: 8px 14px; font-size: 24px; display: flex; align-items: center; gap: 8px; }
.coin { width: 18px; height: 18px; border-radius: 50%; background: #f6c445; box-shadow: 0 0 0 2px var(--line), inset -3px -3px 0 #c98a1b, inset 3px 3px 0 #fff1a8; }

.drawer {
  right: 20px; top: 84px; width: 276px; padding: 16px; font-size: 12px; line-height: 1.6;
  max-height: calc(100vh - 84px - 104px); overflow-y: auto; overscroll-behavior: contain;
  animation: pop-in .14s ease-out;
}
.drawer section + section, .shop + section { margin-top: 12px; }
.shop { padding: 0 0 12px; margin-bottom: 12px; border-bottom: 2px dashed var(--slot-line); }
/* 访客面板里店铺卡下面没有别的内容时，不留一条悬空的虚线 */
.shop:last-child { padding-bottom: 0; margin-bottom: 0; border-bottom: 0; }
/* 子面板（背包、签名簿、经营、改造）的标题也用同一个字号 */
.drawer :deep(h3) { font-size: 24px; line-height: 1.3; margin-right: 40px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.shop-name { margin: 0 40px 2px 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--btn); }
.shop p { margin: 4px 0; }

.redesign { margin: 4px 3px 14px; width: calc(100% - 6px); }
/* 三列等宽：minmax(0, 1fr) 不让长名字把所在列撑宽、把别的列挤出面板；放不下的名字折行。
   左右内边距 2px：桌面面板里格子约 77px，「工作室 · 10」这类三字名加两位价格宽 72px，要留在一行。 */
.items { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 6px; margin-bottom: 12px; }
.item {
  min-width: 0; overflow-wrap: anywhere; font-size: 12px; line-height: 1.3; text-align: center; padding: 8px 2px 6px; color: var(--ink);
  border-radius: var(--r-ctl); background: var(--slot); box-shadow: inset 0 0 0 3px var(--slot-line);
  transition: background-color .12s, transform .08s ease-out;
}
.item:hover, .icon-btn:hover { background: var(--hi); }
/* 图标格子排在一个没有内边距的滚动框里，聚焦圈画在格子里面才不会被裁掉 */
.item:focus-visible, .icon-btn:focus-visible { outline-offset: -3px; }
.item:active, .icon-btn:active { transform: translateY(1px); }
.by { display: block; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 11px; }
.item.contrib { min-width: 0; overflow: hidden; }
.item.contrib .nm { display: block; }
.item .line { display: flex; justify-content: center; max-width: 100%; }
.item .line .by { min-width: 0; display: block; }
.item .nm, .icon-btn .nm { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.item .pr { flex: none; font-size: 11px; margin-right: .3em; }
.icon-btn { min-width: 0; overflow: hidden; }
.icon-btn .nm { display: block; }
.item.sel { box-shadow: inset 0 0 0 3px var(--accent); background: var(--hi); }
.item canvas { image-rendering: pixelated; }
.item img, .item canvas { width: 32px; height: 48px; display: block; margin: 0 auto 4px; }
.pix { image-rendering: pixelated; }
.listing { display: flex; gap: 8px; align-items: center; }
.listing p { margin: 0; min-width: 0; overflow-wrap: anywhere; }
.field { display: block; margin: 8px 0; }
.icons {
  display: grid; grid-template-columns: repeat(auto-fit, minmax(52px, 1fr)); gap: 6px;
  margin-top: 4px; max-height: 200px; overflow-y: auto;
}
.icon-btn {
  font-size: 12px; line-height: 1.3; text-align: center; padding: 4px 2px; color: var(--ink);
  border-radius: var(--r-ctl); background: var(--slot); box-shadow: inset 0 0 0 3px var(--slot-line);
  transition: background-color .12s, transform .08s ease-out;
}
.icon-btn img { display: block; margin: 0 auto 2px; }
.icon-btn.sel { box-shadow: inset 0 0 0 3px var(--accent); background: var(--hi); }

.pair { display: flex; gap: 10px; }
.pair label { flex: 1; }
.pair.tight { align-items: flex-end; }
.pair.tight label { margin: 4px 0; }
.pair.tight .btn { margin-bottom: 7px; }
.shop-actions { margin: 10px 0 8px; display: flex; gap: 12px; }
.rehearsal { margin: 10px 0; padding: 8px 10px; border-radius: var(--r-ctl); background: var(--hi); box-shadow: inset 0 0 0 3px var(--accent); }
.rehearsal p { margin: 6px 0; }
.rehearsal .actions { display: flex; gap: 12px; margin-top: 8px; }
.badge { display: inline-block; margin-right: 6px; padding: 1px 6px; border-radius: var(--r-chip); background: var(--accent); color: var(--btn-ink); }
.daily, .ai-badge { font-size: 12px; padding: 4px 8px; margin-left: 4px; }
.ai-badge { background: var(--accent); --lip: #b96a17; }
.short { display: none; }

.plan { border-top: 2px dashed var(--slot-line); margin-top: 12px; padding-top: 10px; line-height: 1.8; }
.plan .row { display: flex; gap: 8px; align-items: baseline; }
.plan .what { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.plan .row.bad { color: var(--bad); }
.plan .total { margin-top: 6px; font-size: 12px; justify-content: space-between; }
.remove { background: none; color: var(--btn); padding: 0 2px; }
.plan .actions { margin-top: 12px; display: flex; gap: 12px; }

.list { list-style: none; padding: 0; margin: 0; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); overflow-wrap: anywhere; }

.toast { left: 20px; bottom: 96px; padding: 8px 12px; font-size: 12px; line-height: 1.5; max-width: 300px; animation: pop-in .14s ease-out; }

.game > .replay-pos { left: 20px; top: 92px; max-width: calc(100vw - 340px); z-index: 2; }
.game > .summary-pos { left: 50%; top: 50%; transform: translate(-50%, -50%); z-index: 3; }
.shop.past .shop-name { color: var(--ink); }
.pick { margin-top: 0; }
.tabs { display: flex; gap: 12px; margin: 4px 0 12px; }
.history li.later { opacity: .45; }
.history li.hl { border-radius: var(--r-ctl); background: var(--hi); box-shadow: inset 0 0 0 3px var(--accent); padding: 6px; }
.badge.mark { margin-left: 6px; }
.exhibit { margin-bottom: 8px; }
.ex-title { margin: 6px 0 2px; font-size: 18px; color: var(--btn); overflow-wrap: anywhere; }
.ex-desc { white-space: pre-wrap; overflow-wrap: anywhere; }
.badge.private { margin-left: 6px; background: var(--slot); color: var(--ink); }
.creation { margin-top: 6px; padding: 6px 8px; border-radius: var(--r-ctl); background: var(--slot); }
/* 玩家写的正文单独成块：保留换行，不带模板里的缩进空白 */
.creation .words { display: block; margin-top: 2px; white-space: pre-wrap; }
.creation.hidden { opacity: .6; }
.note-btn { display: block; margin-top: 4px; font-size: 12px; }
.note-form { margin-top: 6px; }
.note-form textarea { margin-top: 0; resize: vertical; }
.note-form .row { display: flex; justify-content: space-between; align-items: center; margin-top: 6px; }
.over { color: var(--bad); opacity: 1; }
.toolbar { left: 50%; bottom: 18px; transform: translateX(-50%); padding: 10px 12px; display: flex; gap: 12px; font-size: 12px; }

@media (max-width: 860px) {
  .hud-top { left: 12px; right: 12px; top: 12px; gap: 16px; }
  /* 窄屏按钮用短文字 */
  .full { display: none; }
  .short { display: inline; }
  .hud-coins { padding: 8px 10px; gap: 6px; }
  .daily, .ai-badge { padding: 4px 6px; margin-left: 0; }
  .drawer { left: 12px; right: 12px; top: 100px; width: auto; max-height: 45vh; }
  .toast { left: 12px; right: 12px; bottom: 92px; max-width: none; }
  /* 窄屏抽屉占上半屏，横幅放在工具栏上方，提示再往上让 */
  .game > .replay-pos { left: 12px; right: 12px; top: auto; bottom: 92px; max-width: none; }
  .toast.lifted { bottom: 180px; }
  /* 九个按钮挤一行：边距、间距收紧，描边减到 2px，三个字的名字（我的岛、工作室、签名簿）才放得下 */
  .toolbar { left: 4px; right: 4px; bottom: 12px; transform: none; justify-content: space-between; gap: 4px; padding: 8px 6px; font-size: 12px; }
  .toolbar .btn { --edge: 2px; flex-direction: column; gap: 2px; padding: 4px 0; flex: 1 1 0; min-width: 0; overflow: hidden; }
}
</style>
