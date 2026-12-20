<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { t } from '../i18n'
import { type Weather, animateWeather, modes, period, preferences, weatherAt } from '../weather'
import { createMusic } from '../music'

const key = 'tt.atmosphere'
function load() {
  try { return preferences(localStorage.getItem(key)) }
  catch { return preferences(null) }
}
const settings = reactive(load())
const now = ref(Date.now())
const sky = computed(() => weatherAt(settings.mode, now.value))
// 地图据此在地面上积雪、积水
const emit = defineEmits<{ sky: [Weather] }>()
watch(sky, (s) => emit('sky', s), { immediate: true })
const panel = ref<HTMLDialogElement>()
const canvas = ref<HTMLCanvasElement>()
const failed = ref(false)
let player: ReturnType<typeof createMusic> | undefined
let timer: number

watch(settings, () => {
  try { localStorage.setItem(key, JSON.stringify(settings)) } catch { /* 隐私模式 */ }
  player?.volume(settings.volume)
})
watch([canvas, sky], ([layer, weather], _, cleanup) => {
  if (!layer) return
  const stop = animateWeather(layer, weather)
  if (stop) cleanup(stop)
})

function tick() {
  now.value = Date.now()
  window.clearTimeout(timer)
  timer = window.setTimeout(tick, period - now.value % period)
}
async function syncMusic() {
  if (!settings.music || document.hidden) {
    await player?.pause()
    return
  }
  try {
    player ??= createMusic(settings.volume)
    await player.play()
    failed.value = false
  } catch {
    failed.value = true
    settings.music = false
  }
}
function toggle() {
  settings.music = !settings.music
  void syncMusic()
}
function visible() {
  tick()
  if (player) void syncMusic()
}
function unlock() {
  window.removeEventListener('pointerdown', unlock)
  window.removeEventListener('keydown', unlock)
  if (settings.music) void syncMusic()
}
onMounted(() => {
  tick()
  document.addEventListener('visibilitychange', visible)
  window.addEventListener('pointerdown', unlock)
  window.addEventListener('keydown', unlock)
})
onBeforeUnmount(() => {
  window.clearTimeout(timer)
  document.removeEventListener('visibilitychange', visible)
  window.removeEventListener('pointerdown', unlock)
  window.removeEventListener('keydown', unlock)
  player?.close()
})
</script>

<template>
  <canvas ref="canvas" class="sky" :class="sky" aria-hidden="true" />
  <button class="pixel-box atmosphere" :title="t('scene.atmosphere')"
    :aria-label="t('scene.atmosphere') + ' · ' + t(`scene.${sky}`)" @click="panel?.showModal()">
    <img :src="`/assets/weather/${sky}.svg`" alt="" />
    <span :class="{ playing: settings.music }">♫</span>
  </button>
  <dialog ref="panel" class="pixel-box ambience" aria-labelledby="ambience-title" @click.self="panel?.close()">
    <div class="inside">
      <div class="row">
        <h1 id="ambience-title">{{ t('scene.atmosphere') }}</h1>
        <button class="btn ghost" :aria-label="t('scene.close')" @click="panel?.close()">×</button>
      </div>
      <div class="choices">
        <button v-for="mode in modes" :key="mode" class="btn" :class="{ ghost: settings.mode !== mode }"
          :aria-pressed="settings.mode === mode" @click="settings.mode = mode">
          <img v-if="mode !== 'auto'" :src="`/assets/weather/${mode}.svg`" alt="" />
          <span v-else class="cycle">↻</span>
          {{ t(`scene.${mode}`) }}
        </button>
      </div>
      <p>{{ settings.mode === 'auto' ? t('scene.forecast', { sky: t(`scene.${sky}`) }) : t('scene.localWeather') }}</p>
      <div class="row sound">
        <span>{{ t('scene.music') }}</span>
        <button class="btn" :class="{ ghost: !settings.music }" :aria-pressed="settings.music" @click="toggle">
          {{ settings.music ? t('scene.stopMusic') : t('scene.playMusic') }}
        </button>
      </div>
      <label>{{ t('scene.volume') }} · {{ settings.volume }}%
        <input v-model.number="settings.volume" type="range" min="0" max="100" />
      </label>
      <p v-if="failed" class="error" role="alert">{{ t('scene.soundError') }}</p>
    </div>
  </dialog>
</template>

<style scoped>
.sky { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; image-rendering: pixelated; transition: background-color 1.5s; }
.cloud { background: #39456720; }
.rain { background: #11294f48; }
.snow { background: #d3ecff30; }
.atmosphere { position: absolute; top: 42%; left: 16px; padding: 6px; display: flex; align-items: center; gap: 2px; }
.atmosphere span { opacity: .5; font-size: 16px; }
.atmosphere .playing { color: var(--btn); opacity: 1; }
img { width: 28px; height: 28px; image-rendering: pixelated; }
.ambience { border: none; padding: 0; width: min(390px, calc(100vw - 32px)); }
.ambience::backdrop { background: #16224055; }
.inside { padding: 20px; }
.row { display: flex; align-items: center; justify-content: space-between; }
.row h1 { margin: 0; }
.choices { display: grid; grid-template-columns: repeat(5, 1fr); gap: 10px; margin: 22px 0 14px; }
.choices button { flex-direction: column; padding: 8px 0; }
.cycle { font-size: 24px; line-height: 28px; }
.sound { border-top: 2px solid var(--shade); margin-top: 16px; padding: 16px 0 6px; }
input { accent-color: var(--btn); box-shadow: none; padding: 0; margin: 10px 0 0; cursor: pointer; }
@media (max-width: 400px) { .inside { padding: 14px; } .choices { gap: 8px; } }
@media (prefers-reduced-motion: reduce) { .sky { transition: none; } }
</style>
