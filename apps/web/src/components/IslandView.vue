<script setup lang="ts">
import { type ComponentPublicInstance, computed, reactive, ref, watch } from 'vue'
import {
  type Action,
  ApiError,
  type Building,
  type Icon,
  type Island,
  type IslandEvent,
  type IslandSummary,
  type Kind,
  type Me,
  type Preview,
  type BuyResult,
  api,
  newKey,
} from '../api'
import { paintBuilding } from '../buildingArt'
import { describeEvent, kindName } from '../events'
import { type RehearsalStep, rehearse } from '../rehearsal'
import { ICON_URL, SPRITE_KINDS, spriteUrl } from '../sprites'
import BuyDialog from './BuyDialog.vue'
import InventoryPanel from './InventoryPanel.vue'
import IslandMap from './IslandMap.vue'

const props = defineProps<{ me: Me; islandId: number }>()
const emit = defineEmits<{ navigate: [islandId: number]; refreshMe: [] }>()

const island = ref<Island | null>(null)
const events = ref<IslandEvent[]>([])
const directory = ref<IslandSummary[]>([])
type Panel = 'build' | 'history' | 'world' | 'bag'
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
const ICONS: { value: Icon; label: string }[] = [
  { value: 'coffee', label: '咖啡' },
  { value: 'tea', label: '茶' },
  { value: 'cake', label: '蛋糕' },
  { value: 'bread', label: '面包' },
  { value: 'flower', label: '花' },
  { value: 'gift', label: '礼物' },
]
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

async function load() {
  loadError.value = ''
  try {
    const [i, e] = await Promise.all([api.island(props.islandId), api.events(props.islandId)])
    island.value = i
    events.value = e.events
  } catch (e) {
    loadError.value = e instanceof ApiError ? e.message : '加载失败'
  }
}

/** 购买框用：重读岛屿并返回最新数据。 */
async function reloadIsland(): Promise<Island | null> {
  await load()
  return island.value
}

async function loadDirectory() {
  directory.value = (await api.islands()).islands
}

watch(
  () => props.islandId,
  () => {
    clearDraft()
    tool.value = null
    buyOpen.value = false
    rehearsal.value = null
    void load()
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
watch(panel, (p) => {
  if (p === 'world') void loadDirectory()
})

// 调价输入框默认显示当前单价
watch(
  () => island.value?.shop?.listing?.price,
  (p) => {
    if (p != null) newPrice.value = p
  },
  { immediate: true },
)

const isOwner = computed(() => island.value?.isOwner ?? false)
const listing = computed(() => island.value?.shop?.listing ?? null)
const dailyClaimable = computed(() => props.me.member?.dailyClaimable ?? false)
/** 计划里只有补货 / 调价时，确认按钮不叫「确认建造」。 */
const confirmLabel = computed(() =>
  draft.value.every((a) => a.type === 'restock' || a.type === 'set_price') ? '确认修改' : '确认建造',
)
const balance = computed(() => props.me.member?.balance ?? 0)
const hasShop = computed(() => !!island.value?.shop || draft.value.some((a) => a.type === 'build' && a.kind === 'shop'))
const hasListing = computed(() => !!island.value?.shop?.listing || draft.value.some((a) => a.type === 'list'))

const draftBuildings = computed<Building[]>(() =>
  draft.value.flatMap((a) => (a.type === 'build' ? [{ kind: a.kind, x: a.x, y: a.y, name: a.name ?? null }] : [])),
)

const errorTile = computed(() => {
  const i = previewError.value?.index
  const a = i == null ? undefined : draft.value[i]
  return a?.type === 'build' ? { x: a.x, y: a.y } : null
})

const sceneView = computed(() => ({
  terrain: island.value?.terrain ?? [],
  buildings: island.value?.buildings ?? [],
  draft: draftBuildings.value,
  tool: isOwner.value ? tool.value : null,
  errorTile: errorTile.value,
  islandId: island.value?.id ?? null,
}))

function price(kind: Kind): number {
  return island.value?.prices[kind] ?? 0
}

function describeAction(a: Action): string {
  if (a.type === 'build') return `${kindName(a.kind)}${a.name ? `「${a.name}」` : ''} @ (${a.x}, ${a.y})`
  if (a.type === 'restock') return `补货 ${a.stock} 件`
  if (a.type === 'set_price') return `调价为 ${a.price} 币`
  return `上架「${a.name}」${a.price} 币 × 备货 ${a.stock}`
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

function onTile(x: number, y: number) {
  if (!isOwner.value || !tool.value) return
  if (tool.value === 'shop' && !shopName.value.trim()) {
    notice.value = '先在建造面板填写店名，再点地块放店铺'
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
    notice.value = `已完成，花费 ${preview.value.spent} 币`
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
      notice.value = '网络中断，可再次点击确认（不会重复扣款）'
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
  notice.value = `买到了「${name}」，已放进背包`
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
    notice.value = '领到每日委托 5 币'
    emit('refreshMe')
  } catch (e) {
    if (e instanceof ApiError && e.code !== 'NETWORK') {
      notice.value = e.message
      dailyKey.value = newKey()
      emit('refreshMe')
    } else {
      notice.value = '网络中断，可再次点击领取（不会重复发放）'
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
  if (p === 'history' && drawerOpen.value) void load()
}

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
  notice.value = '访问链接已复制'
}
</script>

<template>
  <div class="game">
    <section class="stage">
      <IslandMap v-if="island" :view="sceneView" @tile="onTile" />
    </section>

    <div class="pixel-box hud-title" :class="{ narrow: dailyClaimable }">
      <span class="owner">{{ island ? `${island.owner.nickname} 的岛` : '加载中…' }}</span>
      <span v-if="island && !isOwner" class="tag">访客</span>
      <small>世界第 {{ me.worldDay }} 天</small>
    </div>
    <div class="pixel-box hud-coins" :title="`${me.player.nickname} 的余额`">
      <span class="coin" /><b data-testid="balance">{{ balance }}</b>
      <button
        v-if="dailyClaimable"
        class="btn daily"
        :disabled="dailyBusy"
        title="余额不足 10 币时，每个世界日可领一次"
        data-testid="claim-daily"
        @click="claimDaily"
      >
        领委托 +5
      </button>
    </div>

    <aside v-if="island && drawerOpen" class="pixel-box drawer">
      <button class="close" aria-label="收起面板" @click="drawerOpen = false">×</button>

      <div v-if="island.shop" class="shop">
        <h3 class="shop-name" :title="island.shop.name ?? ''">{{ island.shop.name }}</h3>
        <p class="muted">主人 {{ island.owner.nickname }}</p>
        <div v-if="island.shop.listing" class="listing">
          <img class="pix" :src="ICON_URL(island.shop.listing.icon)" width="64" height="64" alt="" />
          <p>
            {{ island.shop.listing.name }} · {{ island.shop.listing.price }} 币<br />
            <span class="muted">余 {{ island.shop.listing.stock }} 件</span>
          </p>
        </div>
        <p v-if="island.shop.listing?.description" class="muted">{{ island.shop.listing.description }}</p>
        <p v-else-if="!island.shop.listing" class="muted">还没有上架商品</p>

        <div v-if="listing && !isOwner && me.member" class="shop-actions">
          <button v-if="listing.stock > 0" class="btn" data-testid="buy" @click="buyOpen = true">购买 {{ listing.price }} 币</button>
          <button v-else class="btn off" disabled>已售罄</button>
        </div>

        <template v-if="listing && isOwner">
          <div class="pair tight">
            <label>补货（1–10）<input v-model.number="restockQty" type="number" min="1" max="10" /></label>
            <button class="btn ghost" data-testid="restock" @click="addShopAction({ type: 'restock', stock: Number(restockQty) })">补货</button>
          </div>
          <div class="pair tight">
            <label>新单价（1–20）<input v-model.number="newPrice" type="number" min="1" max="20" /></label>
            <button class="btn ghost" data-testid="set-price" @click="addShopAction({ type: 'set_price', price: Number(newPrice) })">调价</button>
          </div>
          <p class="muted">补货、调价会先加入计划，看过花费再确认。</p>
          <div class="shop-actions">
            <button class="btn ghost" data-testid="rehearse" @click="startRehearsal">演练一次购买</button>
          </div>
        </template>

        <div v-if="rehearsal" class="rehearsal" data-testid="rehearsal" aria-live="polite">
          <span class="badge">{{ rehearsal[rehearsalStep].label }}</span>
          <span class="muted">第 {{ rehearsalStep + 1 }} / {{ rehearsal.length }} 步</span>
          <p>{{ rehearsal[rehearsalStep].text }}</p>
          <div class="actions">
            <button class="btn" @click="nextRehearsalStep">{{ rehearsalStep + 1 < rehearsal.length ? '下一步' : '结束演练' }}</button>
            <button class="btn ghost" @click="rehearsal = null">退出</button>
          </div>
        </div>

        <button v-if="isOwner" class="link" @click="copyLink">复制访问链接</button>
      </div>

      <p v-if="!island.shop && !isOwner && panel === 'build'" class="muted">这座岛还没开店</p>

      <section v-if="panel === 'build' && isOwner">
        <h3>建造</h3>
        <div class="items">
          <button
            v-for="k in BUILD_KINDS"
            :key="k"
            class="item"
            :class="{ sel: tool === k }"
            @click="tool = tool === k ? null : k"
          >
            <img v-if="!failedKinds.has(k)" class="pix" :src="spriteUrl(k)" width="64" height="96" alt="" @error="failedKinds.add(k)" />
            <canvas v-else :ref="(el) => paintIcon(el, k)" width="32" height="48" />
            {{ kindName(k) }} · {{ price(k) }}
          </button>
        </div>
        <label v-if="tool === 'shop'">
          店名
          <input v-model="shopName" maxlength="24" placeholder="例如 Fufu Coffee" />
        </label>

        <template v-if="hasShop && !hasListing">
          <h4>上架第一款商品</h4>
          <label>商品名 <input v-model="product.name" maxlength="24" placeholder="例如 橘猫拿铁" /></label>
          <label>一句介绍 <input v-model="product.description" maxlength="80" /></label>
          <div class="field">
            图标
            <div class="icons" role="group" aria-label="图标">
              <button
                v-for="i in ICONS"
                :key="i.value"
                type="button"
                class="icon-btn"
                :class="{ sel: product.icon === i.value }"
                :aria-pressed="product.icon === i.value"
                @click="product.icon = i.value"
              >
                <img class="pix" :src="ICON_URL(i.value)" width="32" height="32" alt="" />
                {{ i.label }}
              </button>
            </div>
          </div>
          <div class="pair">
            <label>单价（1–20）<input v-model.number="product.price" type="number" min="1" max="20" /></label>
            <label>备货（1–10）<input v-model.number="product.stock" type="number" min="1" max="10" /></label>
          </div>
          <button class="btn" :disabled="!product.name.trim()" @click="addListing">加入计划</button>
        </template>

        <div v-if="draft.length" class="plan" data-testid="plan">
          <div v-for="(a, i) in draft" :key="i" class="row" :class="{ bad: previewError?.index === i }">
            <span class="what">{{ describeAction(a) }}</span>
            <span>{{ preview ? preview.costs[i] : '' }}</span>
            <button class="remove" :aria-label="`移除第 ${i + 1} 项`" @click="removeAction(i)">×</button>
          </div>
          <div v-if="preview" class="row total">
            <span>合计 {{ preview.spent }}</span><span>余 <span data-testid="balance-after">{{ preview.balanceAfter }}</span></span>
          </div>
          <p v-if="previewError" class="error" data-testid="preview-error">
            {{ previewError.index != null ? `第 ${previewError.index + 1} 项：` : '' }}{{ previewError.message }}
          </p>
          <div class="actions">
            <button class="btn" :disabled="!preview || busy" @click="confirm">{{ confirmLabel }}</button>
            <button class="btn ghost" @click="clearDraft">清空</button>
          </div>
        </div>
      </section>

      <section v-if="panel === 'history'">
        <h3>岛史</h3>
        <ol class="list">
          <li v-for="e in events" :key="e.seq">
            <span class="muted">#{{ e.seq }} {{ e.occurredAt.replace('T', ' ').replace('Z', '') }}</span><br />
            {{ describeEvent(e.payload) }}
          </li>
        </ol>
      </section>

      <InventoryPanel v-if="panel === 'bag'" :refresh="bagRefresh" @navigate="(id) => emit('navigate', id)" />

      <section v-if="panel === 'world'">
        <h3>世界地图</h3>
        <ul class="list">
          <li v-for="s in directory" :key="s.id">
            <button class="link" @click="emit('navigate', s.id)">{{ s.ownerNickname }} 的岛</button><br />
            <span class="muted">{{ s.shopName ?? '还没开店' }}</span>
          </li>
        </ul>
      </section>
    </aside>

    <div v-if="loadError" class="pixel-box toast error">{{ loadError }}</div>
    <div v-else-if="notice" class="pixel-box toast">{{ notice }}</div>
    <div v-else-if="isOwner && tool" class="pixel-box toast">点草地放置。实线框可建，虚线加叉不可建。</div>

    <BuyDialog
      v-if="buyOpen && island"
      :island="island"
      :balance="balance"
      :reload="reloadIsland"
      @close="buyOpen = false"
      @bought="onBought"
      @uncertain="refreshAfterBuy"
    />

    <nav class="pixel-box toolbar">
      <button v-if="isOwner" class="btn on" @click="goHome"><span aria-hidden="true">🏝</span>我的岛</button>
      <button v-else class="btn ghost" @click="goHome"><span aria-hidden="true">🏠</span>回家</button>
      <button class="btn ghost" :class="{ on: drawerOpen && panel === 'world' }" @click="openPanel('world')"><span aria-hidden="true">🗺</span>世界地图</button>
      <button v-if="isOwner" class="btn ghost" :class="{ on: drawerOpen && panel === 'build' }" @click="openPanel('build')"><span aria-hidden="true">🔨</span>建造</button>
      <button class="btn ghost" :class="{ on: drawerOpen && panel === 'bag' }" data-testid="open-bag" @click="openPanel('bag')"><span aria-hidden="true">🎒</span>背包</button>
      <button class="btn ghost off" disabled title="即将开放"><span aria-hidden="true">📖</span>签名簿</button>
      <button class="btn ghost" :class="{ on: drawerOpen && panel === 'history' }" @click="openPanel('history')"><span aria-hidden="true">📜</span>岛史</button>
    </nav>
  </div>
</template>

<style scoped>
.game { position: fixed; inset: 0; overflow: hidden; }
.stage { position: absolute; inset: 0; background: var(--sea); }
.game > .pixel-box { position: absolute; z-index: 1; }

.hud-title { left: 20px; top: 20px; padding: 8px 14px; font-size: 24px; max-width: calc(100vw - 200px); }
.hud-title .owner { display: inline-block; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; vertical-align: bottom; }
.hud-title.narrow { max-width: calc(100vw - 300px); }
.hud-title small { display: block; font-size: 12px; opacity: .7; }
.tag { margin-left: 8px; font-size: 12px; padding: 1px 6px; background: var(--line); color: var(--btn-ink); vertical-align: middle; }
.hud-coins { right: 20px; top: 20px; padding: 8px 14px; font-size: 24px; display: flex; align-items: center; gap: 8px; }
.coin { width: 16px; height: 16px; background: #f6c445; box-shadow: inset -3px -3px 0 #c98a1b, inset 3px 3px 0 #fff1a8; }

.drawer {
  right: 20px; top: 84px; width: 272px; padding: 14px; font-size: 12px;
  max-height: calc(100vh - 84px - 104px); overflow-y: auto; overscroll-behavior: contain;
}
.drawer section + section, .shop + section { margin-top: 12px; }
.close { position: absolute; right: 8px; top: 6px; background: none; color: var(--ink); font-size: 24px; line-height: 1; padding: 2px 6px; }
.shop { padding: 0 0 12px; margin-bottom: 12px; border-bottom: 3px dashed var(--slot-line); }
.drawer h3 { font-size: 24px; margin-right: 40px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.shop-name { margin: 0 40px 2px 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--btn); }
.shop p { margin: 4px 0; }

.items { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin-bottom: 12px; }
.item {
  white-space: nowrap; font-size: 12px; text-align: center; padding: 8px 4px 6px; color: var(--ink);
  background: var(--slot); box-shadow: inset 0 0 0 3px var(--slot-line);
}
.item.sel { box-shadow: inset 0 0 0 3px var(--accent); background: var(--hi); }
.item canvas { width: 64px; height: 96px; display: block; margin: 0 auto 4px; image-rendering: pixelated; }
.item img { width: 64px; height: 96px; display: block; margin: 0 auto 4px; }
.pix { image-rendering: pixelated; }
.listing { display: flex; gap: 8px; align-items: center; }
.listing p { margin: 0; }
.field { display: block; margin: 8px 0; }
.icons { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; margin-top: 4px; }
.icon-btn {
  font-size: 12px; text-align: center; padding: 4px 2px; color: var(--ink);
  background: var(--slot); box-shadow: inset 0 0 0 3px var(--slot-line);
}
.icon-btn img { display: block; margin: 0 auto 2px; }
.icon-btn.sel { box-shadow: inset 0 0 0 3px var(--accent); background: var(--hi); }

.pair { display: flex; gap: 10px; }
.pair label { flex: 1; }
.pair.tight { align-items: flex-end; }
.pair.tight label { margin: 4px 0; }
.pair.tight .btn { margin-bottom: 7px; }
.shop-actions { margin: 10px 0 8px; display: flex; gap: 12px; }
.rehearsal { margin: 10px 0; padding: 8px 10px; background: var(--hi); box-shadow: inset 0 0 0 3px var(--accent); }
.rehearsal p { margin: 6px 0; }
.rehearsal .actions { display: flex; gap: 12px; margin-top: 8px; }
.badge { display: inline-block; margin-right: 6px; padding: 1px 6px; background: var(--accent); color: var(--btn-ink); }
.daily { font-size: 12px; padding: 4px 8px; margin-left: 4px; }

.plan { border-top: 3px dashed var(--slot-line); margin-top: 12px; padding-top: 10px; line-height: 1.8; }
.plan .row { display: flex; gap: 8px; align-items: baseline; }
.plan .what { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.plan .row.bad { color: var(--bad); }
.plan .total { margin-top: 6px; font-size: 12px; justify-content: space-between; }
.remove { background: none; color: var(--btn); padding: 0 2px; }
.plan .actions { margin-top: 12px; display: flex; gap: 12px; }

.list { list-style: none; padding: 0; margin: 0; }
.list li { padding: 6px 0; border-bottom: 2px dashed var(--slot-line); overflow-wrap: anywhere; }

.toast { left: 20px; bottom: 96px; padding: 8px 12px; font-size: 12px; max-width: 300px; }
.toolbar { left: 50%; bottom: 18px; transform: translateX(-50%); padding: 10px 12px; display: flex; gap: 12px; font-size: 12px; }

@media (max-width: 860px) {
  .hud-title { left: 12px; top: 12px; max-width: calc(100vw - 190px); }
  .hud-title.narrow { max-width: calc(100vw - 290px); }
  .hud-coins { right: 12px; top: 12px; }
  .drawer { left: 12px; right: 12px; top: 100px; width: auto; max-height: 45vh; }
  .toast { left: 12px; right: 12px; bottom: 92px; max-width: none; }
  .toolbar { left: 8px; right: 8px; bottom: 12px; transform: none; justify-content: space-between; gap: 8px; padding: 8px; font-size: 12px; }
  .toolbar .btn { flex-direction: column; gap: 2px; padding: 4px 2px; flex: 1; min-width: 0; }
}
</style>
