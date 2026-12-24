<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { api, ApiError, newKey, textLength, type Island } from '../api'
import { describeEdit, surfaces, targets, tones } from '../design'
import { kindName } from '../events'
import { t } from '../i18n'
import type { MessageKey } from '../locales'
import type { Edit } from '../generated/Edit'
import type { Target } from '../generated/Target'
import type { Surface } from '../generated/Surface'
import type { Tone } from '../generated/Tone'
import { blockedTiles } from '../wonders'

const props = defineProps<{ island: Island; day: number }>()
const emit = defineEmits<{ refresh: []; saved: [message: string]; back: [] }>()
const modes = {
  move: 'design.mode_move', paint: 'design.mode_paint', pave: 'design.mode_pave',
  river: 'design.mode_river', rename: 'design.mode_rename', remove: 'design.mode_remove',
} as const satisfies Record<string, MessageKey>
const mode = ref<keyof typeof modes>('move')
const target = ref<Target>('town')
const surface = ref<Surface>('stone')
const tone = ref<Tone>('rose')
const name = ref('')
const source = ref('')
const to = ref<[number, number]>()
const tiles = ref<[number, number][]>([])
const error = ref('')
const busy = ref(false)
const selected = computed(() => props.island.buildings.find(b => b.x + ',' + b.y === source.value))
const names = computed(() => ({
  town: props.island.townName ?? t('design.islandOf', { name: props.island.owner.nickname }),
  shop: props.island.shop?.name,
  product: props.island.shop?.listing?.name,
}))
const used = computed(() => props.island.renamed?.[target.value] === props.day)
const edit = computed<Edit | undefined>(() => {
  if (mode.value === 'rename') {
    const n = name.value.trim()
    if (!used.value && names.value[target.value] && n && n !== names.value[target.value] && textLength(n) <= 24)
      return { type: 'rename', target: target.value, name: n }
  } else if (mode.value === 'river') {
    if (tiles.value.length) return { type: 'river', tiles: tiles.value }
  } else if (mode.value === 'pave') {
    if (tiles.value.length) return { type: 'pave', tiles: tiles.value, surface: surface.value }
  } else if (selected.value) {
    const { x, y, kind } = selected.value
    if (mode.value === 'move' && to.value) return { type: 'move', x, y, to: to.value }
    if (mode.value === 'paint' && tone.value !== (props.island.tones?.[source.value] ?? 'original'))
      return { type: 'paint', x, y, tone: tone.value }
    if (mode.value === 'remove' && kind !== 'shop') return { type: 'remove', x, y }
  }
})

function reset() {
  source.value = name.value = error.value = ''
  to.value = undefined
  tiles.value = []
}
watch([mode, target], reset)
watch(() => props.island.terrain.join(''), () => {
  if (!busy.value && tiles.value.length) {
    reset()
    error.value = t('design.terrainChanged')
  }
})
const fillCount = computed(() => tiles.value.filter(([x, y]) => props.island.terrain[y][x] === '=').length)
watch(source, () => { to.value = undefined; error.value = '' })
watch(() => props.island.buildings, (_, previous) => {
  const old = previous.find(b => b.x + ',' + b.y === source.value)
  if (!busy.value && old && old.kind !== selected.value?.kind) reset()
})

function tile(x: number, y: number) {
  if (busy.value || mode.value === 'rename') return
  error.value = ''
  const wonder = blockedTiles(props.island.wonders ?? []).some(c => c.x === x && c.y === y)
  if (mode.value === 'river') {
    if (props.island.terrain[y]?.[x] === '~') { error.value = t('design.openSea'); return }
    if (wonder || props.island.buildings.some(b => b.x === x && b.y === y)) { error.value = t('design.moveBuildingFirst'); return }
  } else if (props.island.terrain[y]?.[x] !== '.') { error.value = t('design.pickLand'); return }
  if (mode.value === 'pave' || mode.value === 'river') {
    const index = tiles.value.findIndex(([u, v]) => x === u && y === v)
    if (index >= 0) tiles.value.splice(index, 1)
    else if (tiles.value.length < 64) tiles.value.push([x, y])
    else error.value = t('design.maxTiles')
    return
  }
  const building = props.island.buildings.find(b => b.x === x && b.y === y)
  if (building) source.value = x + ',' + y
  else if (mode.value === 'move' && selected.value) {
    if (wonder) error.value = t('design.moveBuildingFirst')
    else to.value = [x, y]
  }
  else error.value = t('design.pickBuilding')
}
defineExpose({ tile, edit, source, mode })

let last = '', key = ''
async function save() {
  const change = edit.value
  if (!change || busy.value) return
  busy.value = true
  const { id, version } = props.island
  const fingerprint = JSON.stringify([id, version, change])
  if (fingerprint !== last) { last = fingerprint; key = newKey() }
  try {
    await api.redesign(key, id, version, change)
    reset()
    emit('saved', describeEdit(change))
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : t('design.connectionLost')
    if (e instanceof ApiError && ['STATE_CHANGED', 'RENAME_LIMIT'].includes(e.code)) emit('refresh')
  } finally { busy.value = false }
}
</script>

<template>
  <section class="design">
    <h3>{{ t('design.title') }}</h3>
    <button class="link" @click="emit('back')">{{ t('design.back') }}</button>
    <fieldset :disabled="busy">
      <div class="choices">
        <button v-for="(label, k) in modes" :key="k" class="btn ghost" :class="{ on: k === mode }" @click="mode = k">{{ t(label) }}</button>
      </div>
      <template v-if="mode === 'rename'">
        <p>{{ t('design.renameHint') }}</p>
        <label>{{ t('design.renameTarget') }}
          <select v-model="target">
            <option v-for="(label, k) in targets" :key="k" :value="k">{{ t(label) }}{{ island.renamed?.[k] === day ? t('design.renamedToday') : '' }}</option>
          </select>
        </label>
        <p v-if="!names[target]">{{ t(target === 'shop' ? 'design.needShop' : 'design.needProduct') }}</p>
        <template v-else>
          <p>{{ t('design.currentName', { name: names[target] ?? '' }) }}</p>
          <p v-if="used">{{ t('design.usedToday') }}</p>
          <label v-else>{{ t('design.newName', { n: textLength(name.trim()) }) }}<input v-model="name" :placeholder="t('design.newNamePlaceholder')" /></label>
        </template>
      </template>
      <template v-else-if="mode === 'river'">
        <p>{{ t('design.riverHint') }}</p>
        <p>{{ t('design.riverCount', { dig: tiles.length - fillCount, fill: fillCount }) }}</p>
      </template>
      <template v-else-if="mode === 'pave'">
        <p>{{ t('design.paveHint', { n: tiles.length }) }}</p>
        <div class="choices">
          <button v-for="(label, k) in surfaces" :key="k" class="btn ghost" :class="{ on: k === surface }" @click="surface = k">{{ t(label) }}</button>
        </div>
      </template>
      <template v-else>
        <label>{{ t('design.pickBuildingLabel') }}
          <select v-model="source">
            <option value="">{{ t('design.selectBuilding') }}</option>
            <option v-for="b in island.buildings" :key="b.x + ',' + b.y" :value="b.x + ',' + b.y">{{ kindName(b.kind) }} {{ b.name }} ({{ b.x }},{{ b.y }})</option>
          </select>
        </label>
        <p v-if="mode === 'move'">{{ t('design.moveHint') }}</p>
        <div v-if="mode === 'paint'" class="choices">
          <button v-for="(label, k) in tones" :key="k" class="btn ghost" :class="{ on: k === tone }" @click="tone = k">{{ t(label) }}</button>
        </div>
        <p v-if="mode === 'remove'" class="error">{{ t(selected?.kind === 'shop' ? 'design.shopNoRemove' : 'design.removeWarn') }}</p>
      </template>
      <p v-if="edit" class="preview">{{ describeEdit(edit) }}</p>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <div class="choices">
        <button class="btn" :disabled="!edit" @click="save">{{ busy ? t('design.saving') : t('design.confirmMode', { mode: t(modes[mode]) }) }}</button>
        <button class="link" @click="reset">{{ t('design.cancelPreview') }}</button>
      </div>
    </fieldset>
  </section>
</template>

<style scoped>
.design { line-height: 1.6; overflow-wrap: anywhere; }
fieldset { margin: 0; padding: 0; border: 0; min-width: 0; }
.choices { display: flex; gap: 12px 10px; flex-wrap: wrap; margin: 15px 3px; }
.choices .btn { padding: 5px 8px; }
.preview { background: var(--hi); padding: 8px 10px; border-radius: var(--r-ctl); border-left: 4px solid var(--accent); }
</style>
