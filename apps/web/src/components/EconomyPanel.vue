<script setup lang="ts">
import { ref, watch } from 'vue'
import { resources, type Economy, type Sale, type Resource } from '../economy'
import { spriteUrl } from '../sprites'
import type { Building } from '../api'

const props = defineProps<{
  data?: Economy; busy: boolean; error: string; message: string; seconds: number
  retry?: Sale; buildings: Building[]
}>()
const emit = defineEmits<{ sync: [sale?: Sale] }>()
const selected = ref<Resource>()
const quantity = ref(1)
function amount(key: Resource) { return props.data?.warehouse.goods[key] ?? 0 }
watch(() => selected.value && amount(selected.value), n => {
  if (!n) selected.value = undefined
  else if (quantity.value > n) quantity.value = n
})
function toggle(key: Resource) {
  selected.value = selected.value === key ? undefined : key
  quantity.value = 1
}
function active(key: Resource) {
  return props.buildings.some(b => b.kind === resources[key][2] || (key === 'software' && b.kind === 'desk'))
}
</script>

<template>
  <section class="economy" data-testid="economy">
    <h3>小镇经营</h3>
    <p v-if="error" class="error">{{ error }}
      <button class="link" :disabled="busy" @click="emit('sync', retry)">重试</button>
    </p>
    <template v-if="data">
      <div class="summary">
        <b>{{ busy ? '结算中…' : seconds + ' 秒后结算' }}</b>
        <span>客流预算 {{ data.budget - data.warehouse.spent }} / {{ data.budget }} 币</span>
      </div>
      <p v-if="message" aria-live="polite" class="receipt">{{ message }}</p>
      <p>每 2 分钟结算一轮，离线最多 8 小时。居民每轮最多买 1 件店铺商品，出价上限依次为 5、10、15 币，每 10 轮重置预算与出价。单价超过 15 币时只有玩家会购买。</p>
      <h4>资源仓库 · 每种最多 {{ data.capacity }} 份</h4>
      <div v-for="([name, source, kind], key) in resources" :key="key" class="row">
        <img :src="spriteUrl(kind)" alt="" :class="{ dim: !active(key) }" />
        <div class="label">
          <b>{{ name }} × {{ amount(key) }}</b>
          <div class="bar"><i :style="{ width: amount(key) / data.capacity * 100 + '%' }" /></div>
          <span class="muted">{{ active(key) ? '' : '需建' }}{{ source }}</span>
        </div>
        <button class="btn ghost" :disabled="!amount(key) || busy || !!retry" @click="toggle(key)">
          {{ selected === key && amount(key) ? '收起' : data.prices[key] + ' 币/份' }}
        </button>
        <div v-if="selected === key && amount(key)" class="sell">
          <input v-model.number="quantity" type="number" min="1" :max="amount(key)" :aria-label="name + '出货量'" />
          <button class="link" @click="quantity = amount(key)">全部</button>
          <button class="btn" :disabled="busy || !!retry || !Number.isInteger(quantity) || quantity < 1 || quantity > amount(key)"
            @click="emit('sync', { resource: key, quantity })">出货 +{{ quantity * data.prices[key] }} 币</button>
        </div>
      </div>
      <p>每棵树、谷仓、温室和渔屋每轮各产 1 份。风车每轮消耗 1 小麦磨出 1 面粉。程序员每两轮产 1 份软件，工位不叠加。</p>
      <p>点单价可出货。建水果摊或鱼摊后，每轮还可自动卖出 1 份水果（2 币）或鲜鱼（3 币），与店铺共用客流预算，店铺优先。</p>
    </template>
    <p v-else-if="busy">正在盘点仓库…</p>
  </section>
</template>

<style scoped>
.economy { line-height: 1.5; }
.summary, .sell { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.summary { color: var(--btn); }
.receipt { background: var(--hi); border-left: 4px solid var(--accent); padding: 8px; }
.row { display: grid; grid-template-columns: 32px 1fr auto; align-items: center; gap: 8px; padding: 6px 5px; border-top: 2px solid var(--slot-line); }
.row img { image-rendering: pixelated; width: 32px; }
.dim { opacity: .48; }
.bar { height: 4px; background: var(--shade); margin: 3px 0; }
.bar i { display: block; height: 100%; background: #527b43; }
.sell { grid-column: 1/-1; }
.sell input { width: 65px; margin: 0; }
</style>
