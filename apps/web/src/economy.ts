import { onBeforeUnmount, ref, watch, type Ref } from 'vue'
import { api, ApiError, newKey, type Kind } from './api'
import { t } from './i18n'
import type { MessageKey } from './locales'

/** 资源：[名称词条, 产地词条, 图标用的建筑]。显示时用 t() 取词条。 */
export const resources = {
  fruit: ['economy.res_fruit', 'economy.src_fruit', 'tree'],
  wheat: ['economy.res_wheat', 'economy.src_wheat', 'barn'],
  flour: ['economy.res_flour', 'economy.src_flour', 'windmill'],
  vegetables: ['economy.res_vegetables', 'economy.src_vegetables', 'greenhouse'],
  fish: ['economy.res_fish', 'economy.src_fish', 'boathouse'],
  software: ['economy.res_software', 'economy.src_software', 'studio'],
} as const satisfies Record<string, readonly [MessageKey, MessageKey, Kind]>
export type Resource = keyof typeof resources
export type Sale = { resource: Resource; quantity: number }
type Goods = Partial<Record<Resource, number>>
export type Economy = {
  warehouse: { goods: Goods; round: number; spent: number }
  rounds: number; capped: boolean; nextIn: number; balance: number; version: number
  report: { produced: Goods; milled: number; shop: number; stalls: Goods; income: number }
  proceeds: number; capacity: number; budget: number; prices: Record<Resource, number>
}

export function receipt(result: Economy) {
  const { report, rounds, capped, proceeds } = result
  const lines: string[] = []
  if (rounds) lines.push(t(capped ? 'economy.settledCapped' : 'economy.settled', { minutes: rounds * 2 }))
  for (const [k, n] of Object.entries(report.produced)) lines.push(t('economy.produced', { name: t(resources[k as Resource][0]), n: n ?? 0 }))
  if (report.milled) lines.push(t('economy.milled', { n: report.milled }))
  if (report.shop) lines.push(t('economy.shopSold', { n: report.shop }))
  for (const [k, n] of Object.entries(report.stalls)) lines.push(t('economy.stallSold', { name: t(resources[k as Resource][0]), n: n ?? 0 }))
  if (report.income) lines.push(t('economy.income', { n: report.income }))
  if (proceeds) lines.push(t('economy.proceeds', { n: proceeds }))
  return lines.join(' · ')
}

// 服务端决定经过的时间。只在本岛前台调度，回放、换岛及卸载时取消。
export function useEconomy(id: Ref<number | null>, updated: (result: Economy) => void) {
  const data = ref<Economy>()
  const message = ref('')
  const error = ref('')
  const busy = ref(false)
  const due = ref(0)
  const retry = ref<{ key: string; sale: Sale }>()
  let timer: number | undefined
  let generation = 0

  function schedule(ms: number) {
    window.clearTimeout(timer)
    due.value = Date.now() + ms
    timer = window.setTimeout(() => {
      if (!document.hidden) void sync()
    }, ms)
  }

  async function sync(sale?: Sale) {
    const island = id.value
    if (!island || busy.value) return
    const gen = generation
    const request = retry.value ?? { key: newKey(), sale }
    busy.value = true
    error.value = ''
    try {
      const result = await api.economy(request.key, island, request.sale)
      if (gen !== generation) return
      data.value = result
      retry.value = undefined
      if (result.rounds || result.proceeds) message.value = receipt(result)
      schedule(request.sale && !sale ? 1000 : result.nextIn * 1000 + 100)
      updated(result)
    } catch (e) {
      if (gen !== generation) return
      if (e instanceof ApiError && e.status < 500) {
        retry.value = undefined
        error.value = e.message
        if (e.code === 'RESOURCE_SHORTAGE') schedule(3000)
        else window.clearTimeout(timer)
      } else {
        if (request.sale) retry.value = { key: request.key, sale: request.sale }
        error.value = t('economy.syncFailed')
        schedule(15000)
      }
    } finally {
      if (gen === generation) busy.value = false
    }
  }

  function resume() {
    if (!document.hidden && Date.now() >= due.value) void sync()
  }
  watch(id, () => {
    generation++
    window.clearTimeout(timer)
    busy.value = false
    data.value = retry.value = undefined
    message.value = error.value = ''
    if (id.value) void sync()
  }, { immediate: true })
  document.addEventListener('visibilitychange', resume)
  onBeforeUnmount(() => {
    generation++
    window.clearTimeout(timer)
    document.removeEventListener('visibilitychange', resume)
  })
  return { data, message, error, busy, due, retry, sync }
}
