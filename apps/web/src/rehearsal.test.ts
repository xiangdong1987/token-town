import { describe, expect, it } from 'vitest'
import { rehearse } from './rehearsal'

const LATTE = { name: '橘猫拿铁', price: 5, stock: 5 }

/** 声称金额或库存发生了变化的说法。 */
const CHANGE_CLAIMS = [/[+＋\-−]\s*\d/, /余额/, /已(扣|入账|售出|成交)/, /收入/, /减少|变为|变成/, /→/]

describe('rehearse', () => {
  for (const [name, listing] of [
    ['有货', LATTE],
    ['售罄', { ...LATTE, stock: 0 }],
  ] as const) {
    it(`${name}：每一步都标着「演练」`, () => {
      const steps = rehearse(listing, 'Fufu Coffee')
      expect(steps.length).toBeGreaterThan(1)
      for (const s of steps) {
        expect(s.label).toBe('演练')
        expect(s.text).toContain('演练')
      }
    })

    it(`${name}：没有任何一步声称余额或库存变了`, () => {
      for (const s of rehearse(listing, 'Fufu Coffee')) {
        for (const re of CHANGE_CLAIMS) expect(s.text).not.toMatch(re)
        expect(s.text).not.toContain(`${listing.stock - 1} 件`)
      }
    })
  }

  it('展示商品、单价、数量 1 和总价，并明说不扣库存、不入账', () => {
    const text = rehearse(LATTE, 'Fufu Coffee').map((s) => s.text).join('\n')
    expect(text).toContain('「Fufu Coffee」')
    expect(text).toContain('橘猫拿铁 · 5 币')
    expect(text).toContain('数量 1')
    expect(text).toContain('总价 5 币')
    expect(text).toContain('不扣库存、不入账')
  })

  it('售罄时不走到确认购买', () => {
    const text = rehearse({ ...LATTE, stock: 0 }).map((s) => s.text).join('\n')
    expect(text).toContain('已售罄')
    expect(text).not.toContain('确认购买')
    expect(text).toContain('你的店')
  })
})
