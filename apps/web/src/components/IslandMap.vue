<script setup lang="ts">
import IslandAtmosphere from './IslandAtmosphere.vue'
import Phaser from 'phaser'
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { IslandScene, type SceneView } from '../IslandScene'

const props = defineProps<{ view: SceneView }>()
const emit = defineEmits<{ tile: [x: number, y: number]; artifact: [draft: boolean] }>()

const host = ref<HTMLDivElement>()
let game: Phaser.Game | null = null
let scene: IslandScene | null = null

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
  <IslandAtmosphere />
</template>

<style scoped>
.map {
  width: 100%;
  height: 100%;
  line-height: 0;
}
</style>
