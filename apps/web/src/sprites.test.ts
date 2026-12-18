import { describe, expect, it } from 'vitest'
import { SPRITE_ANCHOR, SPRITE_KINDS, spriteKeyFor } from './sprites'

describe('spriteKeyFor', () => {
  it('已加载时返回键', () => {
    expect(spriteKeyFor('shop', new Set(['sprite-shop']))).toBe('sprite-shop')
  })
  it('未加载时返回 null，调用方回退到代码绘制', () => {
    expect(spriteKeyFor('home', new Set())).toBeNull()
    expect(spriteKeyFor('tree', new Set(['sprite-shop']))).toBeNull()
  })
})

describe('SPRITE_ANCHOR', () => {
  it('每种建筑都有底部居中的锚点', () => {
    for (const k of SPRITE_KINDS) expect(SPRITE_ANCHOR[k]).toEqual({ x: 0.5, y: 1 })
  })
})
