import type Phaser from 'phaser'
import { tileToScreen } from './iso'
import { approachMs, position, visitDuration, type Walker } from './walking'

type Graphics = Phaser.GameObjects.Graphics

function shoppingBag(g: Graphics, x: number, y: number) {
  g.fillStyle(0x592f20).fillRect(x - 2, y - 5, 5, 3).fillRect(x - 3, y - 3, 7, 7)
  g.fillStyle(0xffda86).fillRect(x - 1, y - 4, 3, 1).fillRect(x - 2, y - 2, 5, 5)
  g.fillStyle(0xc95b34).fillRect(x - 1, y, 3, 2).fillRect(x, y - 1, 1, 1)
}

function water(g: Graphics, x: number, y: number, dir: number, ms: number) {
  const tip = Math.round(Math.sin(ms / 180))
  g.fillStyle(0x233d40).fillRect(x - 3, y - 3, 7, 6).fillRect(x - 2, y - 5, 5, 2)
  g.fillStyle(0x5baeab).fillRect(x - 2, y - 2, 5, 4)
  g.fillStyle(0xace9dd).fillRect(x - 2, y - 2, 4, 1)
  for (let i = 0; i < 4; i++) {
    g.fillStyle(0x376f78).fillRect(x + dir * (3 + i), y - Math.round(i * (2 + tip) / 3), 1, 2)
  }
  for (let i = 0; i < 5; i++) {
    const t = ((ms + i * 110) % 550) / 550
    const px = x + dir * Math.round(6 + t * (4 + i % 3))
    const py = y - 2 - tip + Math.round(5 * t * t)
    g.fillStyle(0x238bce).fillRect(px, py, 2, 2)
    g.fillStyle(0xc8faff).fillRect(px, py, 1, 1)
  }
}

/** 建筑内的动作只影响屏幕坐标，原先站的草格保留给居民返回。 */
export function drawVisit(w: Walker, g: Graphics) {
  const { x, y } = position(w)
  let { sx, sy } = tileToScreen(x, y)
  let depth = 10 + x + y
  let frame = w.progress && !w.speech ? 1 + Math.floor(w.progress * 8) : 0
  let flip = w.flip
  let alpha = 1
  let shadow = true
  const visit = w.visit
  if (visit && visit.elapsed >= 0) {
    const { target, elapsed } = visit
    const center = tileToScreen(target.x, target.y)
    const remaining = visitDuration[target.kind] - elapsed
    const t = Math.min(1, elapsed / approachMs, remaining / approachMs)
    const leaving = remaining < approachMs
    depth = 10 + target.x + target.y + 0.9
    if (target.kind === 'fishstall') {
      const dir = flip ? -1 : 1
      sx += dir * 4 * t
      sy -= 2 * t
      if (t === 1) {
        const fx = sx + dir * 6
        const fy = sy - 9 - Math.round(2 * Math.sin(elapsed / 340))
        g.fillStyle(0x244764).fillRect(fx - 4, fy - 2, 8, 4).fillRect(fx - 6, fy - 2, 2, 4)
        g.fillStyle(0x80cbea).fillRect(fx - 3, fy - 1, 6, 2)
        g.fillStyle(0xfff0cc).fillRect(fx - 2, fy + 1, 5, 1)
        g.fillStyle(0x292137).fillRect(fx + 2, fy - 1, 1, 1)
        if (elapsed % 900 < 400) {
          g.fillStyle(0xfff4b0).fillRect(fx + 3, fy - 5, 3, 1).fillRect(fx + 4, fy - 6, 1, 3)
        }
      }
    } else if (target.kind === 'desk') {
      // 固定在显示器右下方，双手与键盘对齐，离座时原路退回。
      sx += (center.sx + 8 - sx) * t
      sy += (center.sy + 7 - sy) * t
      flip = !leaving
      if (t === 1) {
        flip = false
        frame = 10 + Math.floor(elapsed / 140) % 2
        const col = Math.floor(elapsed / 260) % 6
        g.fillStyle(0x95ffbc).fillRect(center.sx - 6 + col, center.sy - 12 - Math.floor(col / 3), 2, 1)
      } else if (!w.speech) {
        frame = 1 + Math.floor(elapsed / 100) % 8
      }
    } else if (target.kind === 'planter') {
      const dir = flip ? -1 : 1
      sx += dir * 3 * t
      sy -= 2 * t
      if (t === 1) water(g, sx + dir * 6, sy - 9, dir, elapsed)
    } else {
      const shop = target.kind === 'shop'
      const destX = center.sx + (shop ? -5 : 0)
      flip = leaving ? destX > sx : destX < sx
      sx += (destX - sx) * t
      sy += (center.sy + (shop ? 3 : -2) - sy) * t
      shadow = t < 0.55
      if (shop) alpha = Math.min(1, (1 - t) * 3)
      if (!shop && t === 1) {
        frame = 9
        flip = true
        const rise = Math.floor(elapsed / 140) % 6
        g.fillStyle(0xfff5cc).fillRect(sx + 6, sy - 20 - rise, 3, 1)
          .fillRect(sx + 7, sy - 19 - rise, 1, 1).fillRect(sx + 6, sy - 18 - rise, 3, 1)
      } else if (!w.speech) {
        frame = 1 + Math.floor(elapsed / 100) % 8
      }
    }
  }
  if (w.bag > 0 && alpha > 0.5) shoppingBag(g, Math.round(sx) + (flip ? -6 : 6), Math.round(sy) - 5)
  return { sx: Math.round(sx), sy: Math.round(sy), depth, alpha, frame, flip, shadow }
}
