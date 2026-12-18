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
  it('锚点为底座最宽行中心（贴图像素）', () => {
    expect(SPRITE_ANCHOR.home).toEqual({ x: 16, y: 33 })
    expect(SPRITE_ANCHOR.shop).toEqual({ x: 16, y: 33 })
    expect(SPRITE_ANCHOR.tree).toEqual({ x: 16, y: 38 })
  })
  it('锚点放在地块中心时，贴图底边不低于中心 16px 以上', () => {
    const H = 48
    for (const k of SPRITE_KINDS) expect(H - SPRITE_ANCHOR[k].y).toBeLessThanOrEqual(16)
  })
})
