<script setup lang="ts">
// 全屏大世界地图：每页 7 座岛，摆在同一片海上；左右箭头翻页。
// 点岛在底部出小卡片，再点「去参观」进岛；双击岛直接进岛。顶栏有搜索、筛选、镇志、回我的岛、关闭。登录玩家和游客共用。
import Phaser from 'phaser'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { ApiError, type IslandSummary, api } from '../api'
import { ICON_URL } from '../sprites'
import { t } from '../i18n'
import { type WorldEntry, WorldScene } from '../WorldScene'
import { type Filter, PAGE_SIZE, matches, pageOf, pickLayout } from '../worldMap'
import ChroniclePanel from './ChroniclePanel.vue'

const props = defineProps<{
  /** 正在看的岛。 */
  currentId: number | null
  /** 自己的岛；游客为 null。 */
  myIslandId: number | null
}>()
const emit = defineEmits<{ navigate: [islandId: number]; close: [] }>()

const islands = ref<IslandSummary[] | null>(null)
const error = ref('')
const query = ref('')
const filter = ref<Filter>('all')
const selected = ref<number | null>(null)
const chronicleOpen = ref(false)
const page = ref(0)
const layout = ref(pickLayout(window.innerWidth, window.innerHeight))

/** 读全部岛的摘要（分页接着读，最多 50 页）。 */
async function load() {
  error.value = ''
  try {
    const all: IslandSummary[] = []
    let after: number | undefined
    for (let i = 0; i < 50; i++) {
      const res = await api.islands(after)
      all.push(...res.islands)
      if (res.next == null) break
      after = res.next
    }
    islands.value = all
    page.value = pageOf(all, props.currentId ?? props.myIslandId)
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('world.loadFailed')
  }
}

const shown = computed(() => (islands.value ?? []).filter((s) => matches(s, filter.value, query.value)))
const pages = computed(() => Math.max(1, Math.ceil(shown.value.length / PAGE_SIZE)))
const onPage = computed(() => shown.value.slice(page.value * PAGE_SIZE, (page.value + 1) * PAGE_SIZE))
const counts = computed(() => {
  const all = islands.value ?? []
  return {
    all: all.length,
    shop: all.filter((s) => matches(s, 'shop', '')).length,
    stock: all.filter((s) => matches(s, 'stock', '')).length,
  }
})
const sel = computed(() => onPage.value.find((s) => s.id === selected.value) ?? null)

watch([query, filter], () => {
  page.value = 0
  selected.value = null
})
function turn(d: number) {
  const next = page.value + d
  if (next < 0 || next >= pages.value) return
  page.value = next
  selected.value = null
}

function islandName(s: IslandSummary): string {
  return s.townName ?? t('island.islandOf', { name: s.ownerNickname })
}
function tagLine(s: IslandSummary): string {
  if (s.listing) {
    const state = s.listing.stock > 0 ? t('world.inStock') : t('world.soldOut')
    return `${s.listing.name} ${t('island.coins', { n: s.listing.price })} · ${state}`
  }
  if (s.shopName) return t('world.shopEmpty', { shop: s.shopName })
  return t('world.noShop')
}

// ---- Phaser ----
const host = ref<HTMLDivElement>()
let game: Phaser.Game | null = null
let scene: WorldScene | null = null

const entries = computed<WorldEntry[]>(() => onPage.value.map((s) => ({ id: s.id, name: islandName(s) })))
function pushEntries() {
  scene?.setPage(entries.value, layout.value)
}
watch([entries, layout], pushEntries)
watch([selected, () => props.currentId, () => props.myIslandId], pushFlags)
function pushFlags() {
  scene?.setFlags({ here: props.currentId, mine: props.myIslandId, selected: selected.value })
}

function visit(id: number) {
  emit('navigate', id)
  emit('close')
}
function onKey(e: KeyboardEvent) {
  if ((e.target as HTMLElement | null)?.tagName === 'INPUT') return
  if (e.key === 'Escape') emit('close')
  if (e.key === 'ArrowLeft') turn(-1)
  if (e.key === 'ArrowRight') turn(1)
}
function onResize() {
  layout.value = pickLayout(window.innerWidth, window.innerHeight)
}

onMounted(() => {
  scene = new WorldScene((id) => (selected.value = id), visit)
  game = new Phaser.Game({
    type: Phaser.AUTO,
    parent: host.value,
    backgroundColor: '#0e6cbb',
    scale: { mode: Phaser.Scale.RESIZE, width: '100%', height: '100%' },
    scene,
    banner: false,
  })
  pushEntries()
  pushFlags()
  void load()
  window.addEventListener('keydown', onKey)
  window.addEventListener('resize', onResize)
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKey)
  window.removeEventListener('resize', onResize)
  game?.destroy(true)
  game = null
  scene = null
})

const FILTERS: Filter[] = ['all', 'shop', 'stock']
const FILTER_KEY = { all: 'world.filterAll', shop: 'world.filterShop', stock: 'world.filterStock' } as const
</script>

<template>
  <div class="overlay" role="dialog" :aria-label="t('world.title')" data-testid="world-map">
    <div ref="host" class="map" />

    <header class="topbar">
      <i class="rivet tl" /><i class="rivet tr" /><i class="rivet bl" /><i class="rivet br" />
      <h3><svg class="compass" width="34" height="34" viewBox="0 0 34 34" aria-hidden="true"><circle cx="17" cy="17" r="10" fill="none" stroke="currentColor" stroke-width="3" /><circle cx="17" cy="17" r="3" fill="currentColor" /><path d="M17 1v9M17 24v9M1 17h9M24 17h9" stroke="currentColor" stroke-width="3" /></svg><span>{{ t('world.title') }}</span><svg class="compass" width="34" height="34" viewBox="0 0 34 34" aria-hidden="true"><circle cx="17" cy="17" r="10" fill="none" stroke="currentColor" stroke-width="3" /><circle cx="17" cy="17" r="3" fill="currentColor" /><path d="M17 1v9M17 24v9M1 17h9M24 17h9" stroke="currentColor" stroke-width="3" /></svg></h3>
      <div class="tools">
        <label class="search">
          <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"><circle cx="7.5" cy="7.5" r="5" fill="none" stroke="currentColor" stroke-width="2.5" /><path d="M11.5 11.5 16 16" stroke="currentColor" stroke-width="3" stroke-linecap="round" /></svg>
          <input v-model="query" type="search" :placeholder="t('world.search')" :aria-label="t('world.search')" data-testid="world-search" />
        </label>
        <button v-for="f in FILTERS" :key="f" class="chip" :class="{ on: filter === f }" :aria-pressed="filter === f" @click="filter = f">
          {{ t(FILTER_KEY[f], { n: counts[f] }) }}
        </button>
        <button class="chip" :class="{ on: chronicleOpen }" data-testid="tab-chronicle" @click="chronicleOpen = !chronicleOpen">{{ t('world.chronicle') }}</button>
        <button v-if="myIslandId != null" class="chip home" @click="visit(myIslandId)">{{ t('world.backHome') }}</button>
      </div>
      <button class="close" :aria-label="t('world.close')" data-testid="world-close" @click="emit('close')">×</button>
    </header>

    <nav v-if="pages > 1" class="pager">
      <button class="pixel-box arrow" :disabled="page === 0" :aria-label="t('world.prevPage')" data-testid="world-prev" @click="turn(-1)"><svg width="14" height="20" viewBox="0 0 14 20" aria-hidden="true"><path d="M11 2 3 10l8 8" fill="none" stroke="currentColor" stroke-width="4" stroke-linecap="square" stroke-linejoin="miter" /></svg></button>
      <span class="pixel-box count" data-testid="world-page">{{ page + 1 }} / {{ pages }}</span>
      <button class="pixel-box arrow" :disabled="page >= pages - 1" :aria-label="t('world.nextPage')" data-testid="world-next" @click="turn(1)"><svg width="14" height="20" viewBox="0 0 14 20" aria-hidden="true"><path d="M3 2l8 8-8 8" fill="none" stroke="currentColor" stroke-width="4" stroke-linecap="square" stroke-linejoin="miter" /></svg></button>
    </nav>

    <aside v-if="chronicleOpen" class="pixel-box chronicle">
      <h4>{{ t('world.chronicle') }}</h4>
      <ChroniclePanel @navigate="visit" />
    </aside>

    <p v-if="error" class="pixel-box status error">{{ error }}</p>
    <p v-else-if="islands === null" class="pixel-box status">{{ t('common.loading') }}</p>
    <p v-else-if="!islands.length" class="pixel-box status">{{ t('world.noIslands') }}</p>
    <p v-else-if="!shown.length" class="pixel-box status">{{ t('world.noMatch') }}</p>

    <div v-if="sel" class="pixel-box card" data-testid="island-popup">
      <button class="close" :aria-label="t('island.closePanel')" @click="selected = null">×</button>
      <b>{{ (sel.id === myIslandId ? '🏠 ' : '') + islandName(sel) }}</b>
      <span class="muted">{{ t('world.meta', { owner: sel.ownerNickname, n: sel.buildings }) }}</span>
      <span v-if="sel.listing" class="row">
        <img class="pix" :src="ICON_URL(sel.listing.icon)" width="16" height="16" alt="" />
        <span>{{ sel.shopName }} · {{ sel.listing.name }} · {{ t('island.coins', { n: sel.listing.price }) }} · {{ t('island.stockLeft', { n: sel.listing.stock }) }}</span>
      </span>
      <span v-else class="muted">{{ tagLine(sel) }}</span>
      <button class="btn" data-testid="island-visit" @click="visit(sel.id)">{{ t('world.visit') }}</button>
    </div>
  </div>
</template>

<style scoped>
.overlay { position: fixed; inset: 0; z-index: 5; background: var(--sea); overflow: hidden; }
.map { position: absolute; inset: 0; line-height: 0; }
/* 顶栏：一块木牌，四角铆钉，标题居中，下面一行搜索和筛选 */
.topbar {
  position: absolute; left: 0; right: 0; top: 16px; margin: 0 auto; width: fit-content; max-width: calc(100vw - 24px);
  display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 10px 44px 14px;
  color: #4a2a12; background: #dba76a; border: 5px solid #4a2a12; border-radius: 12px;
  box-shadow: inset 0 0 0 4px #f0c98f, inset 0 -10px 0 0 #c98f52, 0 5px 0 rgba(0, 0, 0, .25);
}
.rivet { position: absolute; width: 10px; height: 10px; border-radius: 50%; background: #7a4a22; box-shadow: inset 2px 2px 0 #b98250; }
.rivet.tl { left: 8px; top: 8px; } .rivet.tr { right: 8px; top: 8px; }
.rivet.bl { left: 8px; bottom: 8px; } .rivet.br { right: 8px; bottom: 8px; }
.topbar h3 { margin: 0; display: flex; align-items: center; gap: 28px; font-size: 40px; letter-spacing: 4px; line-height: 1.1; white-space: nowrap; }
.compass { color: #6b3d18; flex: none; }
.tools { display: flex; flex-wrap: wrap; justify-content: center; align-items: center; gap: 10px; }
.search {
  display: flex; align-items: center; gap: 8px; margin: 0; padding: 0 12px; width: 300px; height: 40px;
  background: #f8e3bd; border: 3px solid #8a5a2c; border-radius: 10px; color: #6b3d18;
}
.search input { all: unset; flex: 1 1 auto; min-width: 0; font: inherit; font-size: 16px; color: #4a2a12; }
.search input::placeholder { color: #a8834f; }
.chip {
  height: 40px; padding: 0 16px; font-size: 18px; color: #4a2a12; white-space: nowrap;
  background: #ecc48c; border: 3px solid #8a5a2c; border-radius: 8px; box-shadow: inset 0 -3px 0 #d2a065;
}
.chip:hover { filter: brightness(1.06); }
.chip.on, .chip.home { background: #7a4318; border-color: #4a2a12; color: #ffe9c4; box-shadow: inset 0 -3px 0 #5a2f10; }
.close { position: absolute; right: 18px; top: 10px; background: none; color: #4a2a12; font-size: 28px; line-height: 1; padding: 2px 6px; }
.pager { position: absolute; left: 50%; bottom: 20px; transform: translateX(-50%); display: flex; align-items: center; gap: 16px; }
.arrow { width: 48px; height: 44px; padding: 0; color: var(--btn); display: flex; align-items: center; justify-content: center; }
.arrow svg { display: block; }
.arrow:disabled { opacity: .4; cursor: not-allowed; }
.arrow:not(:disabled):hover { filter: brightness(1.08); }
.arrow:not(:disabled):active { transform: translateY(2px); }
.count { margin: 0; padding: 8px 14px; font-size: 14px; }
.chronicle { position: absolute; right: 20px; top: 110px; width: 300px; max-height: calc(100vh - 200px); overflow-y: auto; padding: 14px; font-size: 12px; z-index: 1; }
.chronicle h4 { margin: 0 0 8px; font-size: 16px; }
.status { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); padding: 10px 14px; }
.card {
  position: absolute; left: 50%; bottom: 84px; transform: translateX(-50%); width: min(340px, calc(100vw - 24px));
  padding: 12px 40px 12px 14px; display: flex; flex-direction: column; gap: 4px; font-size: 12px; z-index: 1;
}
.card b { font-weight: 400; font-size: 18px; color: var(--btn); }
.card .row { display: flex; align-items: flex-start; gap: 6px; }
.card .row img { flex: none; margin-top: 2px; image-rendering: pixelated; }
.card > .btn { align-self: flex-start; margin: 6px 3px 3px; }

@media (max-width: 860px) {
  .topbar { left: 8px; right: 8px; top: 8px; width: auto; max-width: none; padding: 8px 14px 12px; }
  .topbar h3 { font-size: 26px; gap: 12px; }
  .compass { width: 24px; height: 24px; }
  .search { width: 100%; height: 36px; }
  .chip { height: 34px; padding: 0 10px; font-size: 14px; }
  .chronicle { left: 12px; right: 12px; width: auto; top: auto; bottom: 70px; max-height: 45vh; }
  .pager { bottom: 12px; }
}
</style>
