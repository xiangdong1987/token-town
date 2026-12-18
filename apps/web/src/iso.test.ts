import { describe, expect, it } from 'vitest'
import { MAP_SIZE, screenToTile, tileToScreen } from './iso'

describe('等距坐标', () => {
  it('每个地块中心都换算回同一地块', () => {
    for (let y = 0; y < MAP_SIZE; y++) {
      for (let x = 0; x < MAP_SIZE; x++) {
        const { sx, sy } = tileToScreen(x, y)
        expect(screenToTile(sx, sy)).toEqual({ x, y })
      }
    }
  })

  it('地图外返回 null', () => {
    expect(screenToTile(0, 0)).toBeNull()
    const { sx, sy } = tileToScreen(31, 31)
    expect(screenToTile(sx, sy + 20)).toBeNull()
  })
})
