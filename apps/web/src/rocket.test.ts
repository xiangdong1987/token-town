import { describe, expect, it } from 'vitest'
import { ROCKET_APOGEE, ROCKET_CYCLE, rocketOffset, rocketPose } from './rocket'

describe('rocketPose', () => {
  it('待命时立在台上，没有火焰', () => {
    expect(rocketPose(0)).toEqual({ phase: 'idle', lift: 0, shake: 0, alpha: 1, flame: 0, smoke: 0 })
    expect(rocketPose(14999).phase).toBe('idle')
  })
  it('点火时不离台，只抖动并喷火', () => {
    const p = rocketPose(16000)
    expect(p.phase).toBe('ignite')
    expect(p.lift).toBe(0)
    expect(Math.abs(p.shake)).toBe(1)
    expect(p.flame).toBeGreaterThan(0)
  })
  it('升空越飞越快，最后飞出画面并淡出', () => {
    const a = rocketPose(17000).lift
    const b = rocketPose(18000).lift
    const c = rocketPose(19000).lift
    expect(a).toBeGreaterThan(0)
    expect(b - a).toBeGreaterThan(a)
    expect(c - b).toBeGreaterThan(b - a)
    expect(rocketPose(19499).alpha).toBeLessThan(0.1)
    expect(rocketPose(20000)).toMatchObject({ phase: 'away', alpha: 0, lift: ROCKET_APOGEE })
  })
  it('回收时喷着火减速，正好落回台上', () => {
    const a = rocketPose(21000).lift
    const b = rocketPose(22000).lift
    const c = rocketPose(23000).lift
    expect(a).toBeGreaterThan(b)
    expect(a - b).toBeGreaterThan(b - c)
    expect(rocketPose(22000).flame).toBe(1)
    expect(rocketPose(23499).lift).toBe(0)
    expect(rocketPose(23600)).toMatchObject({ phase: 'landed', lift: 0, alpha: 1, flame: 0 })
  })
  it('循环往复，偏移只是平移时间', () => {
    expect(rocketPose(ROCKET_CYCLE + 17000)).toEqual(rocketPose(17000))
    expect(rocketPose(1000, 16000)).toEqual(rocketPose(17000))
    expect(rocketPose(-1).phase).toBe('landed')
  })
})

describe('rocketOffset', () => {
  it('落在一个循环内，相邻格子不同', () => {
    for (const [x, y] of [[0, 0], [12, 15], [31, 31]]) {
      expect(rocketOffset(x, y)).toBeGreaterThanOrEqual(0)
      expect(rocketOffset(x, y)).toBeLessThan(ROCKET_CYCLE)
    }
    expect(rocketOffset(12, 15)).not.toBe(rocketOffset(13, 15))
  })
})
