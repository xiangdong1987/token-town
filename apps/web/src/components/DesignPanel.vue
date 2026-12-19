<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { api, ApiError, newKey, textLength, type Island } from '../api'
import { describeEdit, surfaces, targets, tones } from '../design'
import { kindName } from '../events'
import type { Edit } from '../generated/Edit'
import type { Target } from '../generated/Target'
import type { Surface } from '../generated/Surface'
import type { Tone } from '../generated/Tone'

const props = defineProps<{ island: Island; day: number }>()
const emit = defineEmits<{ refresh: []; saved: [message: string]; back: [] }>()
const modes = { move: '搬迁', paint: '换色', pave: '铺地', river: '河道', rename: '改名', remove: '拆除' } as const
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
  town: props.island.townName ?? props.island.owner.nickname + ' 的岛',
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
    error.value = '地形已更新，请重新选择'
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
  if (mode.value === 'river') {
    if (props.island.terrain[y]?.[x] === '~') { error.value = '外海不能改造'; return }
    if (props.island.buildings.some(b => b.x === x && b.y === y)) { error.value = '请先移走建筑'; return }
  } else if (props.island.terrain[y]?.[x] !== '.') { error.value = '请选择陆地'; return }
  if (mode.value === 'pave' || mode.value === 'river') {
    const index = tiles.value.findIndex(([u, v]) => x === u && y === v)
    if (index >= 0) tiles.value.splice(index, 1)
    else if (tiles.value.length < 64) tiles.value.push([x, y])
    else error.value = '单次最多选择 64 格'
    return
  }
  const building = props.island.buildings.find(b => b.x === x && b.y === y)
  if (building) source.value = x + ',' + y
  else if (mode.value === 'move' && selected.value) to.value = [x, y]
  else error.value = '请点建筑底座，或在列表里选择建筑'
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
    error.value = e instanceof ApiError ? e.message : '连接中断，请重试'
    if (e instanceof ApiError && ['STATE_CHANGED', 'RENAME_LIMIT'].includes(e.code)) emit('refresh')
  } finally { busy.value = false }
}
</script>

<template>
  <section class="design">
    <h3>小镇改造</h3>
    <button class="link" @click="emit('back')">← 返回建造</button>
    <fieldset :disabled="busy">
      <div class="choices">
        <button v-for="(label, k) in modes" :key="k" class="btn ghost" :class="{ on: k === mode }" @click="mode = k">{{ label }}</button>
      </div>
      <template v-if="mode === 'rename'">
        <p>三个名称每个世界日各可修改一次。玩家昵称不变。</p>
        <label>改名对象
          <select v-model="target">
            <option v-for="(label, k) in targets" :key="k" :value="k">{{ label }}{{ island.renamed?.[k] === day ? ' · 今日已改' : '' }}</option>
          </select>
        </label>
        <p v-if="!names[target]">{{ target === 'shop' ? '开店后可以改店名' : '上架后可以改商品名' }}</p>
        <template v-else>
          <p>当前名称 · {{ names[target] }}</p>
          <p v-if="used">今日已修改，下个世界日可再改。</p>
          <label v-else>新名称 · {{ textLength(name.trim()) }}/24<input v-model="name" placeholder="输入新名称" /></label>
        </template>
      </template>
      <template v-else-if="mode === 'river'">
        <p>点河水填成陆地，点空地挖出河道。再点一次取消。挖河会移除铺装，外海和建筑所在格不可修改。</p>
        <p>挖河 {{ tiles.length - fillCount }} 格 · 填河 {{ fillCount }} 格 · 最多 64 格</p>
      </template>
      <template v-else-if="mode === 'pave'">
        <p>点选陆地预览，重复点击取消。已选 {{ tiles.length }}/64 格。</p>
        <div class="choices">
          <button v-for="(label, k) in surfaces" :key="k" class="btn ghost" :class="{ on: k === surface }" @click="surface = k">{{ label }}</button>
        </div>
      </template>
      <template v-else>
        <label>点建筑底座或从列表选择
          <select v-model="source">
            <option value="">选择建筑</option>
            <option v-for="b in island.buildings" :key="b.x + ',' + b.y" :value="b.x + ',' + b.y">{{ kindName(b.kind) }} {{ b.name }} ({{ b.x }},{{ b.y }})</option>
          </select>
        </label>
        <p v-if="mode === 'move'">选好建筑后，点空闲陆地预览新位置。</p>
        <div v-if="mode === 'paint'" class="choices">
          <button v-for="(label, k) in tones" :key="k" class="btn ghost" :class="{ on: k === tone }" @click="tone = k">{{ label }}</button>
        </div>
        <p v-if="mode === 'remove'" class="error">{{ selected?.kind === 'shop' ? '店铺只能搬迁或换色，以保留库存与交易记录。' : '拆除不退币，确认后无法撤销。' }}</p>
      </template>
      <p v-if="edit" class="preview">{{ describeEdit(edit) }}</p>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <div class="choices">
        <button class="btn" :disabled="!edit" @click="save">{{ busy ? '保存中…' : '确认' + modes[mode] }}</button>
        <button class="link" @click="reset">取消预览</button>
      </div>
    </fieldset>
  </section>
</template>

<style scoped>
.design { line-height: 1.6; overflow-wrap: anywhere; }
fieldset { margin: 0; padding: 0; border: 0; min-width: 0; }
.choices { display: flex; gap: 12px 10px; flex-wrap: wrap; margin: 15px 3px; }
.choices .btn { padding: 5px 8px; }
.preview { background: var(--hi); padding: 8px; border-left: 4px solid var(--accent); }
</style>
