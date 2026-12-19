import { expect, it } from 'vitest'
import { receipt, type Economy } from './economy'
import { describeEvent, replayNodes } from './events'
import { setLocale } from './i18n'

it('离线收据区分产量、加工、居民消费与手动出货', () => {
  const summary = receipt({
    rounds: 240, capped: true, proceeds: 6,
    report: { produced: { fish: 3, flour: 1 }, milled: 1, shop: 2, stalls: { fish: 2 }, income: 16 },
  } as Economy)
  for (const text of ['8 小时上限', '鲜鱼 +3', '面粉 +1', '消耗小麦 1', '店铺售出 2 件', '售出鲜鱼 2 份', '消费 +16 币', '出货 +6 币']) {
    expect(summary).toContain(text)
  }
})

it('居民成交有回放节点，和真实跨岛成交分开', () => {
  const payload = { type: 'npc_sale', quantity: 3, price: 4, stock: 2 } as const
  expect(describeEvent(payload)).toContain('收入 12 币，余 2 件')
  expect(replayNodes([{ seq: 9, occurredAt: '', actor: '岛主', payload }])).toEqual([{ seq: 9, label: '居民购买 3 件后' }])
})

it('英文收据', () => {
  setLocale('en', false)
  try {
    const summary = receipt({
      rounds: 1, capped: false, proceeds: 0,
      report: { produced: { fish: 3 }, milled: 0, shop: 0, stalls: { fruit: 1 }, income: 2 },
    } as Economy)
    expect(summary).toBe('Settled 2 min · Fish +3 · Stall sold 1 Fruit · Resident spending +2 coins')
  } finally {
    setLocale('zh', false)
  }
})
