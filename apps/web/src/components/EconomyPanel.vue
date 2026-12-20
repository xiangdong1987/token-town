<script setup lang="ts">
import { ref, watch } from 'vue'
import { resources, type Economy, type Sale, type Resource } from '../economy'
import { spriteUrl } from '../sprites'
import { t } from '../i18n'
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
    <h3>{{ t('economy.title') }}</h3>
    <p v-if="error" class="error">{{ error }}
      <button class="link" :disabled="busy" @click="emit('sync', retry)">{{ t('economy.retry') }}</button>
    </p>
    <template v-if="data">
      <div class="summary">
        <b>{{ busy ? t('economy.settling') : t('economy.nextIn', { n: seconds }) }}</b>
        <span>{{ t('economy.budget', { left: data.budget - data.warehouse.spent, total: data.budget }) }}</span>
      </div>
      <p v-if="message" aria-live="polite" class="receipt">{{ message }}</p>
      <p>{{ t('economy.rules') }}</p>
      <h4>{{ t('economy.warehouse', { n: data.capacity }) }}</h4>
      <div v-for="([name, source, kind], key) in resources" :key="key" class="row">
        <img :src="spriteUrl(kind)" alt="" :class="{ dim: !active(key) }" />
        <div class="label">
          <b>{{ t(name) }} × {{ amount(key) }}</b>
          <div class="bar"><i :style="{ width: amount(key) / data.capacity * 100 + '%' }" /></div>
          <span class="muted">{{ active(key) ? t(source) : t('economy.needs', { source: t(source) }) }}</span>
        </div>
        <button class="btn ghost" :disabled="!amount(key) || busy || !!retry" @click="toggle(key)">
          {{ selected === key && amount(key) ? t('economy.collapse') : t('economy.unitPrice', { price: data.prices[key] }) }}
        </button>
        <div v-if="selected === key && amount(key)" class="sell">
          <input v-model.number="quantity" type="number" min="1" :max="amount(key)" :aria-label="t('economy.shipQty', { name: t(name) })" />
          <button class="link" @click="quantity = amount(key)">{{ t('economy.all') }}</button>
          <button class="btn" :disabled="busy || !!retry || !Number.isInteger(quantity) || quantity < 1 || quantity > amount(key)"
            @click="emit('sync', { resource: key, quantity })">{{ t('economy.ship', { n: quantity * data.prices[key] }) }}</button>
        </div>
      </div>
      <p>{{ t('economy.production') }}</p>
      <p>{{ t('economy.stalls') }}</p>
    </template>
    <p v-else-if="busy">{{ t('economy.counting') }}</p>
  </section>
</template>

<style scoped>
.economy { line-height: 1.5; }
.summary, .sell { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.summary { color: var(--btn); }
.receipt { background: var(--hi); border-radius: var(--r-ctl); border-left: 4px solid var(--accent); padding: 8px 10px; }
.row { display: grid; grid-template-columns: 32px 1fr auto; align-items: center; gap: 8px; padding: 6px 5px; border-top: 2px solid var(--slot-line); }
.row img { image-rendering: pixelated; width: 32px; }
.dim { opacity: .48; }
.bar { height: 6px; border-radius: 3px; background: var(--shade); margin: 3px 0; overflow: hidden; }
.bar i { display: block; height: 100%; border-radius: 3px; background: #527b43; }
.sell { grid-column: 1/-1; }
.sell input { width: 65px; margin: 0; }
</style>
