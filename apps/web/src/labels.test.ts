import { describe, expect, it } from 'vitest'
import { shortLabel } from './labels'

describe('shortLabel', () => {
  it('16 字以内原样显示', () => {
    expect(shortLabel('Fufu Coffee')).toBe('Fufu Coffee')
    expect(shortLabel('一二三四五六七八九十一二三四五六')).toBe('一二三四五六七八九十一二三四五六')
  })
  it('超过 16 字保留前 15 字加省略号', () => {
    const name = 'abcdefghijklmnopqrstuvwx'
    expect(name.length).toBe(24)
    expect(shortLabel(name)).toBe('abcdefghijklmno…')
  })
})
