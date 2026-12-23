<script setup lang="ts">
// 游客（未登录）参观：只读看岛、小店和世界地图；买东西、建造、留言要登录。
import { computed, ref, watch } from 'vue'
import { ApiError, type Island, api } from '../api'
import { type AuthNotice, githubStartUrl } from '../auth'
import { previewDesign } from '../design'
import { builtWonders, wonderAt } from '../wonders'
import { bylineOf } from '../contrib'
import { bylineText, infoSignFor } from '../labels'
import { ICON_URL } from '../sprites'
import { t } from '../i18n'
import BuildingInfoSign from './BuildingInfoSign.vue'
import IslandMap from './IslandMap.vue'
import LocaleSwitch from './LocaleSwitch.vue'
import WonderCard from './WonderCard.vue'
import WorldMapOverlay from './WorldMapOverlay.vue'

const props = defineProps<{
  /** 地址栏里的岛；为 null 时参观世界里的第一座岛。 */
  islandId: number | null
  /** 本服是否启用 GitHub 登录。 */
  github: boolean
  /** 可以不要邀请码、直接用 GitHub 入驻。 */
  openSignup: boolean
  flash: AuthNotice | null
}>()
const emit = defineEmits<{ navigate: [islandId: number] }>()

const githubLogin = githubStartUrl('login')
const island = ref<Island | null>(null)
const empty = ref(false)
const error = ref('')
const worldOpen = ref(false)
const drawerOpen = ref(!window.matchMedia('(max-width: 860px)').matches)
const inviteOpen = ref(false)
const invite = ref('')
const signupOpen = ref(false)
const nickname = ref('')

let gen = 0
async function load() {
  const g = ++gen
  error.value = ''
  try {
    let id = props.islandId
    if (id == null) {
      const first = (await api.islands()).islands[0]
      if (g !== gen) return
      if (!first) {
        empty.value = true
        return
      }
      id = first.id
    }
    const i = await api.island(id)
    if (g === gen) island.value = i
  } catch (e) {
    if (g === gen) error.value = e instanceof ApiError ? e.message : t('common.loadFailed')
  }
}
watch(() => props.islandId, load, { immediate: true })

/** 点中的奇观或贡献装饰：显示信息牌（内置建筑与未收录的不弹）。 */
const inspectedAt = ref<{ x: number; y: number } | null>(null)
/** 点中格子上的奇观；它的信息牌优先于建筑的。 */
const inspectedWonder = computed(() => {
  const at = inspectedAt.value
  return (at && wonderAt(island.value?.wonders ?? [], at.x, at.y)) || null
})
const inspected = computed(() => {
  const at = inspectedWonder.value ? null : inspectedAt.value
  const b = at && island.value?.buildings.find((b) => b.x === at.x && b.y === at.y)
  return b && infoSignFor(b.kind) ? b : null
})
watch(() => props.islandId, () => (inspectedAt.value = null))
function onTile(x: number, y: number) {
  inspectedAt.value = { x, y }
}

const sceneView = computed(() => ({
  replaying: false,
  inStock: (island.value?.shop?.listing?.stock ?? 0) > 0,
  ...(island.value ? previewDesign(island.value) : { buildings: [], terrain: [] }),
  wonders: island.value ? builtWonders(island.value) : [],
  draft: [],
  tool: null,
  errorTile: null,
  islandId: island.value?.id ?? null,
}))
const title = computed(() =>
  island.value ? island.value.townName ?? t('island.islandOf', { name: island.value.owner.nickname }) : t('common.loading'),
)
const listing = computed(() => island.value?.shop?.listing ?? null)

function navigate(id: number) {
  emit('navigate', id)
}
function signup() {
  const name = nickname.value.trim()
  if (name) location.assign(githubStartUrl('signup', { nickname: name }))
}
function useInvite() {
  const code = invite.value.trim()
  if (code) location.assign(`/join?code=${encodeURIComponent(code)}`)
}
</script>

<template>
  <main v-if="empty" class="center">
    <div class="pixel-box card">
      <h1>Token Town</h1>
      <p>{{ t('world.noIslands') }} {{ openSignup ? '' : t('app.inviteOnly') }}</p>
      <p v-if="flash" :class="flash.ok ? 'notice' : 'error'" role="status">{{ flash.text }}</p>
      <form v-if="openSignup" class="invite" data-testid="signup-github" @submit.prevent="signup">
        <input v-model="nickname" maxlength="16" :placeholder="t('auth.nickname')" :aria-label="t('auth.nickname')" required />
        <button class="btn" :disabled="!nickname.trim()">{{ t('auth.joinGithub') }}</button>
      </form>
      <a v-if="github" class="btn" :class="{ ghost: openSignup }" :href="githubLogin" data-testid="login-github">{{ t('app.loginGithub') }}</a>
    </div>
  </main>
  <div v-else class="game" data-testid="guest-view">
    <section class="stage">
      <IslandMap v-if="island" :view="sceneView" @tile="onTile" />
    </section>

    <BuildingInfoSign v-if="inspected" :building="inspected" @close="inspectedAt = null" />
    <WonderCard
      v-if="inspectedWonder && island"
      :key="inspectedWonder.id"
      :wonder="inspectedWonder"
      :owner-name="island.owner.nickname"
      :is-owner="false"
      :logged-in="false"
      :replaying="false"
      @close="inspectedAt = null"
    />

    <div class="hud-top">
      <div class="pixel-box hud-title">
        <span class="owner">{{ title }}</span>
        <small>{{ island ? island.owner.nickname + ' · ' : '' }}{{ t('world.guestTag') }}</small>
      </div>
      <div class="pixel-box banner" data-testid="guest-banner">
        <div class="banner-text">
          <b>{{ t('world.guestTitle') }}</b>
          <span class="muted">{{ t('world.guestHint') }}</span>
        </div>
        <div class="banner-actions">
          <a v-if="github" class="btn" :href="githubLogin" data-testid="login-github">{{ t('app.loginGithub') }}</a>
          <button
            v-if="openSignup"
            class="btn ghost"
            :class="{ on: signupOpen }"
            data-testid="open-signup"
            @click="(signupOpen = !signupOpen), (inviteOpen = false)"
          >{{ t('auth.joinGithub') }}</button>
          <button class="btn ghost" :class="{ on: inviteOpen }" @click="(inviteOpen = !inviteOpen), (signupOpen = false)">{{ t('world.haveInvite') }}</button>
          <LocaleSwitch />
        </div>
        <form v-if="signupOpen" class="invite" data-testid="signup-github" @submit.prevent="signup">
          <input v-model="nickname" maxlength="16" :placeholder="t('auth.nickname')" :aria-label="t('auth.nickname')" required />
          <button class="btn" :disabled="!nickname.trim()">{{ t('auth.joinGithub') }}</button>
        </form>
        <form v-if="inviteOpen" class="invite" @submit.prevent="useInvite">
          <input v-model="invite" :placeholder="t('world.invitePlaceholder')" :aria-label="t('world.invitePlaceholder')" required />
          <button class="btn" :disabled="!invite.trim()">{{ t('world.enter') }}</button>
        </form>
      </div>
    </div>

    <aside v-if="drawerOpen" class="pixel-box drawer">
      <button class="close" :aria-label="t('island.closePanel')" @click="drawerOpen = false">×</button>
      <section class="shop" data-testid="guest-shop">
        <template v-if="island?.shop">
          <h3 class="shop-name">{{ island.shop.name ?? t('island.noShop') }}</h3>
          <p class="muted">{{ t('world.ownerShop', { owner: island.owner.nickname, n: island.buildings.length }) }}</p>
          <div v-if="listing" class="listing">
            <img class="pix" :src="ICON_URL(listing.icon)" width="48" height="48" alt="" />
            <p>
              {{ listing.name }} · {{ t('island.coins', { n: listing.price }) }}<br />
              <span class="muted">{{ t('island.stockLeft', { n: listing.stock }) }}</span>
              <template v-if="bylineOf(listing.icon, 'icon')"><br /><span class="muted" data-testid="byline">{{ bylineText(bylineOf(listing.icon, 'icon') ?? '') }}</span></template>
            </p>
          </div>
          <p v-if="listing?.description" class="muted">{{ listing.description }}</p>
          <p v-else-if="!listing" class="muted">{{ t('island.noListing') }}</p>
          <div v-if="listing" class="buy">
            <button class="btn" disabled>{{ t('world.buy') }}</button>
            <span class="muted">{{ t('world.loginToBuy') }}</span>
          </div>
        </template>
        <template v-else-if="island">
          <h3>{{ title }}</h3>
          <p class="muted">{{ t('world.noShop') }}</p>
        </template>
        <p v-else-if="!error" class="muted">{{ t('common.loading') }}</p>
      </section>
    </aside>

    <div v-if="error" class="pixel-box toast error">{{ error }}</div>
    <div v-else-if="flash" class="pixel-box toast" :class="{ error: !flash.ok }" role="status">{{ flash.text }}</div>

    <WorldMapOverlay v-if="worldOpen" :current-id="island?.id ?? null" :my-island-id="null" @navigate="navigate" @close="worldOpen = false" />

    <nav class="pixel-box toolbar">
      <button class="btn ghost" :class="{ on: drawerOpen }" data-testid="guest-open-shop" @click="drawerOpen = !drawerOpen">
        <span aria-hidden="true">🏪</span><span class="full">{{ t('world.shopTab') }}</span><span class="short">{{ t('world.shopShort') }}</span>
      </button>
      <button class="btn ghost" :class="{ on: worldOpen }" data-testid="guest-open-world" @click="worldOpen = true">
        <span aria-hidden="true">🗺</span><span class="full">{{ t('world.title') }}</span><span class="short">{{ t('world.mapShort') }}</span>
      </button>
      <a v-if="github" class="btn" :href="githubLogin"><span aria-hidden="true">🔑</span>{{ t('world.login') }}</a>
    </nav>
  </div>
</template>

<style scoped>
.game { position: fixed; inset: 0; overflow: hidden; }
.stage { position: absolute; inset: 0; background: var(--sea); }
.game > .pixel-box { position: absolute; z-index: 1; }
.hud-top {
  position: absolute; z-index: 1; left: 20px; right: 20px; top: 20px;
  display: flex; align-items: flex-start; gap: 20px; pointer-events: none;
}
.hud-top > * { pointer-events: auto; }
.hud-title { flex: 0 1 auto; min-width: 0; padding: 8px 14px; font-size: 24px; }
.hud-title .owner { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.hud-title small { display: block; font-size: 12px; opacity: .7; }
.banner { flex: 0 1 auto; margin: 0 auto; display: flex; flex-wrap: wrap; align-items: center; gap: 10px 16px; padding: 8px 14px; background: var(--hi); }
.banner-text { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.banner-text b { font-weight: 400; color: var(--btn); }
.banner-actions { display: flex; align-items: center; gap: 12px; margin: 0 3px; }
.invite { display: flex; gap: 12px; align-items: center; flex-basis: 100%; }
.invite input { margin: 0; }
.drawer {
  right: 20px; top: 120px; width: 276px; padding: 16px; font-size: 12px; line-height: 1.6;
  max-height: calc(100vh - 120px - 104px); overflow-y: auto; overscroll-behavior: contain;
  animation: pop-in .14s ease-out;
}
.drawer h3 { font-size: 24px; margin-right: 40px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.shop-name { color: var(--btn); }
.shop p { margin: 4px 0; }
.listing { display: flex; gap: 8px; align-items: center; margin: 8px 0; }
.listing p { margin: 0; min-width: 0; overflow-wrap: anywhere; }
.pix { image-rendering: pixelated; }
.buy { display: flex; align-items: center; gap: 12px; margin: 12px 3px 3px; }
.toast { left: 20px; bottom: 96px; padding: 8px 12px; font-size: 12px; line-height: 1.5; max-width: 300px; animation: pop-in .14s ease-out; }
.toolbar { left: 50%; bottom: 18px; transform: translateX(-50%); padding: 10px 12px; display: flex; gap: 12px; font-size: 12px; }
.short { display: none; }

@media (max-width: 860px) {
  .hud-top { left: 12px; right: 12px; top: 12px; flex-direction: column; gap: 12px; }
  .hud-title { font-size: 18px; max-width: 100%; }
  .banner { margin: 0; width: 100%; }
  .banner-text .muted { display: none; }
  .full { display: none; }
  .short { display: inline; }
  .drawer { left: 12px; right: 12px; top: auto; bottom: 92px; width: auto; max-height: 45vh; }
  .toast { left: 12px; right: 12px; bottom: 92px; max-width: none; }
  /* 九个按钮挤一行：边距、间距收紧，描边减到 2px，三个字的名字（我的岛、工作室、签名簿）才放得下 */
  .toolbar { left: 4px; right: 4px; bottom: 12px; transform: none; justify-content: space-between; gap: 4px; padding: 8px 6px; }
  .toolbar .btn { --edge: 2px; flex-direction: column; gap: 2px; padding: 4px 0; flex: 1 1 0; min-width: 0; overflow: hidden; }
}
</style>
