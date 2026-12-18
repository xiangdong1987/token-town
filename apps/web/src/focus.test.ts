import { describe, expect, it } from 'vitest'
import { shouldRefocus } from './focus'

describe('shouldRefocus', () => {
  it('首次拿到岛、换岛时重新对焦', () => {
    expect(shouldRefocus(null, 1)).toBe(true)
    expect(shouldRefocus(1, 2)).toBe(true)
  })
  it('同岛更新或无岛时不回中', () => {
    expect(shouldRefocus(1, 1)).toBe(false)
    expect(shouldRefocus(1, null)).toBe(false)
  })
})
