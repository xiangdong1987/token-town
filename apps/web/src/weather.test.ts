import { describe, expect, it } from 'vitest'
import { modes, period, preferences, weatherAt } from './weather'
import score from './score.json'

describe('岛屿天气和音乐', () => {
  it('自动模式按时间切换，手动模式不随时间改变', () => {
    expect(weatherAt('auto', period - 1)).toBe('sun')
    expect(weatherAt('auto', period)).toBe('cloud')
    expect(Array.from({ length: 7 }, (_, i) => weatherAt('auto', period * i)))
      .toEqual(['sun', 'cloud', 'rain', 'cloud', 'sun', 'snow', 'sun'])
    for (const mode of modes.slice(1)) expect(weatherAt(mode, 0)).toBe(mode)
  })

  it('首次使用静音，异常配置回退，保留零音量', () => {
    const defaults = { mode: 'auto', volume: 35, music: false }
    for (const raw of [null, 'null', '{', '{"mode":"bad","music":"false","volume":"50"}'])
      expect(preferences(raw)).toEqual(defaults)
    const saved = { mode: 'rain', volume: 0, music: true }
    expect(preferences(JSON.stringify(saved))).toEqual(saved)
    expect(preferences('{"volume":200}').volume).toBe(100)
  })

  it('循环乐谱每小节有四个和弦音和八个旋律位置', () => {
    expect(score.length).toBeGreaterThan(0)
    for (const { chord, notes } of score) {
      expect(chord).toHaveLength(4)
      expect(notes).toHaveLength(8)
      expect([...chord, ...notes].every(n => Number.isInteger(n) && n >= 0 && n <= 127)).toBe(true)
    }
  })
})
