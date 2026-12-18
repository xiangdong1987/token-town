<script setup lang="ts">
import Phaser from 'phaser'
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { CANVAS_H, CANVAS_W, IslandScene, type SceneView } from '../IslandScene'

const props = defineProps<{ view: SceneView }>()
const emit = defineEmits<{ tile: [x: number, y: number] }>()

const host = ref<HTMLDivElement>()
let game: Phaser.Game | null = null
let scene: IslandScene | null = null

onMounted(() => {
  scene = new IslandScene((x, y) => emit('tile', x, y))
  game = new Phaser.Game({
    type: Phaser.AUTO,
    parent: host.value,
    width: CANVAS_W,
    height: CANVAS_H,
    backgroundColor: '#2f5a75',
    pixelArt: true,
    scale: { mode: Phaser.Scale.FIT, autoCenter: Phaser.Scale.CENTER_HORIZONTALLY },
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
</template>

<style scoped>
.map {
  width: 100%;
  line-height: 0;
}
</style>
