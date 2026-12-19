import type Phaser from 'phaser'
import type { Resident } from './residents'

// 站立帧保留原图。两步共八帧，靴子轮流着地，膝盖弯曲时身体略微下沉。
export function walkTexture(textures: Phaser.Textures.TextureManager, role: Resident) {
  const key = 'walk-' + role
  if (textures.exists(key)) return key
  const source = textures.get('person-' + role).getSourceImage() as HTMLImageElement
  const sheet = textures.createCanvas(key, 32 * 10, 32)
  if (!sheet) return 'person-' + role
  const ctx = sheet.context
  ctx.imageSmoothingEnabled = false
  ctx.drawImage(source, 0, 0)
  sheet.add(0, 0, 0, 0, 32, 32)
  const stride = [2, 1, 0, -1, -2, -1, 0, 1]
  const lift = [0, 0, 0, 0, 0, 1, 2, 1]
  for (let frame = 0; frame < 8; frame++) {
    const x = (frame + 1) * 32
    const bob = frame % 4 === 2 ? 1 : 0
    for (const leg of [0, 1]) {
      const phase = (frame + leg * 4) % 8
      const foot = x + 10 + leg * 6 + stride[phase]
      const y = 28 - lift[phase]
      ctx.fillStyle = '#40251e'
      ctx.fillRect(foot, 25 - bob, 4, y - 23 + bob)
      ctx.fillRect(foot, y, 5, 3)
      ctx.fillStyle = '#8d4a2d'
      ctx.fillRect(foot + 1, y, 3, 2)
    }
    ctx.drawImage(source, 0, 0, 32, 27, x, -bob + 1, 32, 27)
    sheet.add(frame + 1, 0, x, 0, 32, 32)
  }
  // 坐姿：膝盖向前，鞋尖从座位边缘垂下。
  const seat = 32 * 9
  ctx.drawImage(source, 0, 0, 32, 24, seat, 3, 32, 24)
  for (const x of [seat + 11, seat + 18]) {
    ctx.fillStyle = '#40251e'
    ctx.fillRect(x, 24, 6, 6)
    ctx.fillRect(x + 2, 28, 6, 3)
    ctx.fillStyle = '#87513b'
    ctx.fillRect(x + 1, 25, 4, 3)
    ctx.fillStyle = '#cf8544'
    ctx.fillRect(x + 3, 28, 4, 1)
  }
  sheet.add(9, 0, seat, 0, 32, 32)
  sheet.refresh()
  return key
}
