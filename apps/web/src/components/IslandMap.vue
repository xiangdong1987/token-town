<script setup lang="ts">
import IslandAtmosphere from './IslandAtmosphere.vue'
import Phaser from 'phaser'
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { IslandScene, type SceneView } from '../IslandScene'
import type { Weather } from '../weather'

const props = defineProps<{ view: SceneView }>()
const emit = defineEmits<{ tile: [x: number, y: number]; artifact: [draft: boolean] }>()

const host = ref<HTMLDivElement>()
let game: Phaser.Game | null = null
let scene: IslandScene | null = null
// 天气面板先于场景建好，这里记住当前天气，场景一建好就交给它
let sky: Weather = 'sun'
function onSky(s: Weather) {
  sky = s
  scene?.setWeather(s)
}

onMounted(() => {
  scene = new IslandScene(
    (x, y) => emit('tile', x, y),
    (draft) => emit('artifact', draft),
  )
  game = new Phaser.Game({
    type: Phaser.AUTO,
    parent: host.value,
    backgroundColor: '#0e6cbb',
    pixelArt: true,
    roundPixels: true,
    scale: { mode: Phaser.Scale.RESIZE, width: '100%', height: '100%' },
    scene,
    banner: false,
  })
  scene.setWeather(sky)
  scene.setView(props.view)
})

watch(
  () => props.view,
  (v) => scene?.setView(v),
  { deep: true },
)

onBeforeUnmount(() => {
  game?.destroy(true)
  game = null
  scene = null
})
</script>

<template>
  <div ref="host" class="map" />
  <IslandAtmosphere @sky="onSky" />
</template>

<style scoped>
.map {
  width: 100%;
  height: 100%;
  line-height: 0;
}
</style>
