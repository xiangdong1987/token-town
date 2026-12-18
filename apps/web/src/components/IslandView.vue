<script setup lang="ts">
import { computed, ref, watch } from 'vue'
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
  api,
  newKey,
} from '../api'
import { describeEvent, kindName } from '../events'
import IslandMap from './IslandMap.vue'

const props = defineProps<{ me: Me; islandId: number }>()
const emit = defineEmits<{ navigate: [islandId: number]; refreshMe: [] }>()

const island = ref<Island | null>(null)
const events = ref<IslandEvent[]>([])
const directory = ref<IslandSummary[]>([])
const panel = ref<'build' | 'history' | 'world'>('build')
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
  { value: 'coffee', label: '☕ 咖啡' },
  { value: 'tea', label: '🍵 茶' },
  { value: 'cake', label: '🍰 蛋糕' },
  { value: 'bread', label: '🍞 面包' },
  { value: 'flower', label: '🌼 花' },
  { value: 'gift', label: '🎁 礼物' },
]
const product = ref({ name: '', description: '', icon: 'coffee' as Icon, price: 5, stock: 5 })

const SHOP_REF = 'shop1'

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

async function loadDirectory() {
  directory.value = (await api.islands()).islands
}

watch(
  () => props.islandId,
  () => {
    clearDraft()
    tool.value = null
    void load()
  },
  { immediate: true },
)
watch(panel, (p) => {
  if (p === 'world') void loadDirectory()
})

const isOwner = computed(() => island.value?.isOwner ?? false)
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
}))

function price(kind: Kind): number {
  return island.value?.prices[kind] ?? 0
}

function describeAction(a: Action): string {
  if (a.type === 'build') return `${kindName(a.kind)}${a.name ? `「${a.name}」` : ''} @ (${a.x}, ${a.y})`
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
    notice.value = '先在左侧填写店名，再点地块放店铺'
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

const visitLink = computed(() => `${location.origin}/island/${props.islandId}`)
async function copyLink() {
  await navigator.clipboard.writeText(visitLink.value)
  notice.value = '访问链接已复制'
}
</script>

<template>
  <div class="layout">
    <header class="topbar">
      <strong>{{ island ? `${island.owner.nickname} 的岛` : '加载中…' }}</strong>
      <span v-if="island && !isOwner" class="tag">访客</span>
      <span class="spacer" />
      <span>{{ me.player.nickname }} · 余额 <b data-testid="balance">{{ balance }}</b></span>
    </header>

    <p v-if="loadError" class="error">{{ loadError }}</p>

    <main v-if="island" class="body">
      <section class="stage">
        <IslandMap :view="sceneView" @tile="onTile" />
      </section>

      <aside class="side">
        <div v-if="island.shop" class="card shop">
          <h3>{{ island.shop.name }}</h3>
          <p class="muted">主人 {{ island.owner.nickname }}</p>
          <p v-if="island.shop.listing">
            {{ ICONS.find((i) => i.value === island!.shop!.listing!.icon)?.label.split(' ')[0] }}
            {{ island.shop.listing.name }} · {{ island.shop.listing.price }} 币<br />
            <span class="muted">余 {{ island.shop.listing.stock }} 件</span>
          </p>
          <p v-if="island.shop.listing?.description" class="muted">{{ island.shop.listing.description }}</p>
          <p v-else-if="!island.shop.listing" class="muted">还没有上架商品</p>
          <button v-if="isOwner" class="link" @click="copyLink">复制访问链接</button>
        </div>

        <div v-if="panel === 'build' && isOwner" class="card">
          <h3>建造</h3>
          <div class="tools">
            <button v-for="k in (['home', 'tree', 'shop'] as Kind[])" :key="k" :class="{ active: tool === k }" @click="tool = tool === k ? null : k">
              {{ kindName(k) }} · {{ price(k) }}
            </button>
          </div>
          <label v-if="tool === 'shop'">
            店名
            <input v-model="shopName" maxlength="24" placeholder="例如 Fufu Coffee" />
          </label>
          <p class="muted" v-if="tool">点击地图上的草地放置。实线框可建，虚线加叉不可建。</p>

          <template v-if="hasShop && !hasListing">
            <h4>上架第一款商品</h4>
            <label>商品名 <input v-model="product.name" maxlength="24" placeholder="例如 橘猫拿铁" /></label>
            <label>一句介绍 <input v-model="product.description" maxlength="80" /></label>
            <label>
              图标
              <select v-model="product.icon">
                <option v-for="i in ICONS" :key="i.value" :value="i.value">{{ i.label }}</option>
              </select>
            </label>
            <div class="row">
              <label>单价（1–20）<input v-model.number="product.price" type="number" min="1" max="20" /></label>
              <label>备货（1–10）<input v-model.number="product.stock" type="number" min="1" max="10" /></label>
            </div>
            <button :disabled="!product.name.trim()" @click="addListing">加入计划</button>
          </template>
        </div>

        <div v-if="panel === 'build' && isOwner && draft.length" class="card" data-testid="plan">
          <h3>计划</h3>
          <ol class="plan">
            <li v-for="(a, i) in draft" :key="i" :class="{ bad: previewError?.index === i }">
              <span>{{ describeAction(a) }}</span>
              <span class="muted">{{ preview ? `${preview.costs[i]} 币` : '' }}</span>
              <button class="link" @click="removeAction(i)">移除</button>
            </li>
          </ol>
          <p v-if="preview">
            合计 <b>{{ preview.spent }}</b> 币，确认后余额 <b data-testid="balance-after">{{ preview.balanceAfter }}</b>
          </p>
          <p v-if="previewError" class="error" data-testid="preview-error">
            {{ previewError.index != null ? `第 ${previewError.index + 1} 项：` : '' }}{{ previewError.message }}
          </p>
          <div class="row">
            <button :disabled="!preview || busy" @click="confirm">确认</button>
            <button class="secondary" @click="clearDraft">清空</button>
          </div>
        </div>

        <div v-if="panel === 'history'" class="card">
          <h3>岛史</h3>
          <ol class="history">
            <li v-for="e in events" :key="e.seq">
              <span class="muted">#{{ e.seq }} {{ e.occurredAt.replace('T', ' ').replace('Z', '') }}</span><br />
              {{ describeEvent(e.payload) }}
            </li>
          </ol>
        </div>

        <div v-if="panel === 'world'" class="card">
          <h3>世界目录</h3>
          <ul class="history">
            <li v-for="s in directory" :key="s.id">
              <button class="link" @click="emit('navigate', s.id)">{{ s.ownerNickname }} 的岛</button>
              <span class="muted">{{ s.shopName ?? '还没开店' }}</span>
            </li>
          </ul>
        </div>

        <p v-if="notice" class="notice">{{ notice }}</p>
      </aside>
    </main>

    <nav class="bottombar">
      <button v-if="me.member" @click="emit('navigate', me.member.islandId); panel = 'build'">{{ isOwner ? '我的岛' : '回家' }}</button>
      <button :class="{ active: panel === 'world' }" @click="panel = 'world'">世界目录</button>
      <button v-if="isOwner" :class="{ active: panel === 'build' }" @click="panel = 'build'">建造</button>
      <button :class="{ active: panel === 'history' }" @click="panel = 'history'; load()">岛史</button>
    </nav>
  </div>
</template>
