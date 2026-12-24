import { describe, expect, it } from 'vitest'
import { type Pickable, topmostAt } from './pick'

/** 一块 32×96 的墙：脚下的地块中心在 (100, 200)，只有下面 40 行不透明。 */
const wall = (over: Partial<Pickable> = {}): Pickable => ({
  x: 100, y: 200, width: 32, height: 96, originX: 0.5, originY: 88 / 96, depth: 20, ...over,
})
const lower40 = (_: Pickable, __: number, py: number) => py >= 56

describe('点中最上面的不透明像素', () => {
  it('点墙面高处也算点中，不只是脚下的地块', () => {
    const w = wall()
    expect(topmostAt([w], 100, 175, lower40)).toBe(w)
  })

  it('点到透明处或画布外不算', () => {
    expect(topmostAt([wall()], 100, 150, lower40)).toBeNull()
    expect(topmostAt([wall()], 116, 190, () => true)).toBeNull()
    expect(topmostAt([wall()], 83.9, 190, () => true)).toBeNull()
    expect(topmostAt([wall()], 100, 208, () => true)).toBeNull()
  })

  it('换算成贴图里的整数像素', () => {
    const seen: number[][] = []
    topmostAt([wall()], 84.6, 112.4, (_, px, py) => { seen.push([px, py]); return true })
    expect(seen).toEqual([[0, 0]])
  })

  it('重叠时取深度大的，和给的顺序无关；它透明才轮到后面的', () => {
    const back = wall()
    const front = wall({ depth: 21 })
    expect(topmostAt([front, back], 100, 190, () => true)).toBe(front)
    expect(topmostAt([back, front], 100, 190, () => true)).toBe(front)
    expect(topmostAt([back, front], 100, 190, (p) => p !== front)).toBe(back)
  })

  it('深度相同取后画的', () => {
    const a = wall()
    const b = wall()
    expect(topmostAt([a, b], 100, 190, () => true)).toBe(b)
  })
})
