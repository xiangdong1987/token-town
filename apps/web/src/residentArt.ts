import type Phaser from 'phaser'
import type { Resident } from './residents'

// 站立帧保留原图。两步共八帧，靴子轮流着地，膝盖弯曲时身体略微下沉。
export function walkTexture(textures: Phaser.Textures.TextureManager, role: Resident) {
  const key = 'walk-' + role
  if (textures.exists(key)) return key
  const source = textures.get('person-' + role).getSourceImage() as HTMLImageElement
  const sheet = textures.createCanvas(key, 32 * (role === 'programmer' ? 12 : 10), 32)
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
  if (role === 'programmer') {
    for (const frame of [10, 11]) {
      drawTyping(ctx, frame * 32, frame === 10)
      sheet.add(frame, 0, frame * 32, 0, 32, 32)
    }
  }
  sheet.refresh()
  return key
}

// 按地图上的 20×20 显示尺寸绘制侧坐姿，保留耳机、眼镜和连帽衫。
function drawTyping(ctx: CanvasRenderingContext2D, offset: number, down: boolean) {
  const palette: Record<string, string> = {
    '#': '#261918', h: '#392627', H: '#60403a', s: '#ffcb91', b: '#e18a58',
    t: '#124248', T: '#246363', a: '#58a69c', w: '#a2552b', W: '#e59b52', p: '#493435',
  }
  const pixels = [
    '         ##',
    '      ###hh####',
    '     #HHhhhtTth#',
    '    #hhhhhaTthhh#',
    '   #hhhHhhTthhhH#',
    '    #hsshhTthhhh#',
    '   #####h#aaa#hh#',
    '   #s#s###Ttt#h#',
    '    #sssb#Ttt#h#',
    '     #bbbh#tt##',
    '      ###tTTTT#',
    '       #tTaTTtt###',
    '     ##tTTTttt#WW#',
    '    #pp#tttttt#ww#',
    '    #p##tttt#WWw#',
    '   #ww#####WWww##',
    '   ####  #ww###w#',
    '         #w#  #w#',
    '         #w#  ###',
    '         ###',
  ]
  function row(y: number, line: string) {
    for (let x = 0; x < line.length; x++) {
      if (line[x] === ' ') continue
      ctx.fillStyle = palette[line[x]]
      ctx.fillRect(offset + Math.round(x * 1.6), Math.round(y * 1.6), 2, 2)
    }
  }
  pixels.forEach((line, y) => row(y, line))
  row(down ? 7 : 8, '    ssT')
  row(down ? 8 : 7, '   ssb')
  row(9, '    aTT')
  row(10, '    #tTT')
}
