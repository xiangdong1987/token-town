// 把 groundWeather.ts 算出的积雪和水坑画进岛屿场景。只管显示，没有任何规则。
import type Phaser from 'phaser'
import type { SceneView } from './IslandScene'
import { FADE, type GroundTile, type Puddle, approach, groundTiles, puddles, ripple, targets } from './groundWeather'
import { TILE_H } from './iso'
import { rowWidth, tileHash, tileTop } from './terrainArt'
import type { Weather } from './weather'
import { blockedTiles } from './wonders'

/**
 * 盖在地形和贴地点缀（0.5）之上，在船、代码画的建筑（1）和一切立着的东西之下：
 * 雪埋住小花小草，水坑映在铺装上，房子和树照常立在上面。
 */
const SNOW_DEPTH = 0.6
const WET_DEPTH = 0.55
const PUDDLE_DEPTH = 0.62

const C = {
  snow: 0xf4f8fb, snowShade: 0xdbe6ee, snowSparkle: 0xffffff,
  ice: 0xcfe6f2, iceLine: 0xf2fbff,
  wet: 0x1d3a5c,
  puddle: 0x5d8fbf, puddleDeep: 0x4a7aab, puddleRim: 0xa9d3ee, ripple: 0xd6f0fb,
}

/** 水坑每行的宽度（等距的扁椭圆）。 */
const PUDDLE_ROWS: Record<0 | 1, number[]> = { 0: [4, 8, 10, 8, 4], 1: [6, 12, 16, 16, 12, 6] }

function diamondRows(g: Phaser.GameObjects.Graphics, cx: number, top: number) {
  for (let row = 0; row < TILE_H; row++) {
    const w = rowWidth(row)
    g.fillRect(cx - w / 2, top + row, w, 1)
  }
}

export class GroundWeatherLayer {
  private snow!: Phaser.GameObjects.Graphics
  private wet!: Phaser.GameObjects.Graphics
  private pools!: Phaser.GameObjects.Graphics
  private ripples!: Phaser.GameObjects.Graphics
  private sky: Weather = 'sun'
  private level = { snow: 0, rain: 0 }
  private spots: Puddle[] = []
  private layout = ''
  private reduced = false
  /** 收到过第一次天气没有。 */
  private settled = false
  /** 上一帧的时间（毫秒）。 */
  private last: number | null = null

  constructor(private scene: Phaser.Scene) {}

  create() {
    this.wet = this.scene.add.graphics().setDepth(WET_DEPTH).setAlpha(0)
    this.snow = this.scene.add.graphics().setDepth(SNOW_DEPTH).setAlpha(0)
    this.pools = this.scene.add.graphics().setDepth(PUDDLE_DEPTH).setAlpha(0)
    this.ripples = this.scene.add.graphics().setDepth(PUDDLE_DEPTH + 0.01)
    this.reduced = matchMedia('(prefers-reduced-motion: reduce)').matches
  }

  setWeather(sky: Weather) {
    this.sky = sky
    // 刚进岛时雪已经下了一阵，直接是积满的样子；之后换天气才慢慢积、慢慢化。
    // 不要动画的人也直接看到结果。
    if (this.reduced || !this.settled) {
      this.settled = true
      const on = targets(sky)
      this.level = { snow: on.snow ? 1 : 0, rain: on.rain ? 1 : 0 }
      this.apply()
    }
  }

  /** 地形、铺装或占地变了才重画；其余刷新不动。 */
  sync(view: SceneView) {
    if (!this.snow) return
    const occupied = [...view.buildings, ...view.draft, ...blockedTiles(view.wonders ?? [])]
    const layout = JSON.stringify([view.terrain, view.paving ?? null, occupied.map((b) => [b.x, b.y])])
    if (layout === this.layout) return
    this.layout = layout
    const tiles = groundTiles(view.terrain, view.paving)
    this.spots = puddles(view.terrain, view.paving, occupied)
    this.drawSnow(tiles)
    this.drawWet(tiles)
    this.drawPools()
  }

  update(time: number) {
    if (!this.snow) return
    const on = targets(this.sky)
    // 用真实时间差，不用 Phaser 平滑、限幅过的 delta（标签页被节流时它会远慢于真实时间）。
    // 切到后台很久再回来时一次最多推进一秒，免得雪瞬间落满。
    const step = this.last === null ? 0 : Math.min(Math.max(0, time - this.last), 1000)
    this.last = time
    this.level = {
      snow: approach(this.level.snow, on.snow, step, FADE.snow),
      rain: approach(this.level.rain, on.rain, step, FADE.rain),
    }
    this.apply()
    this.drawRipples(time, on.rain)
  }

  private apply() {
    this.snow.setAlpha(this.level.snow).setVisible(this.level.snow > 0)
    // 地面湿透只是压暗一点；水坑比湿地慢一步出现
    this.wet.setAlpha(this.level.rain * 0.16).setVisible(this.level.rain > 0)
    this.pools.setAlpha(Math.max(0, this.level.rain * 1.4 - 0.4)).setVisible(this.level.rain > 0.3)
  }

  private drawSnow(tiles: GroundTile[]) {
    const g = this.snow.clear()
    for (const { x, y, kind } of tiles) {
      const { cx, top } = tileTop(x, y)
      const h = tileHash(x, y)
      if (kind === 'river') {
        // 河面结一层薄冰，露出一点底下的水色
        g.fillStyle(C.ice, 0.85)
        diamondRows(g, cx, top)
        g.fillStyle(C.iceLine, 1).fillRect(cx - 6 + (h % 5), top + 6, 7, 1).fillRect(cx + (h >>> 3) % 4, top + 10, 4, 1)
        continue
      }
      // 铺装上的雪被踩过、薄一些，隐约露出砖石
      g.fillStyle(C.snow, kind === 'paved' ? 0.8 : 1)
      diamondRows(g, cx, top)
      // 背光的右下半边略灰，看得出地块的起伏
      g.fillStyle(C.snowShade, kind === 'paved' ? 0.8 : 1)
      for (let row = TILE_H / 2; row < TILE_H; row++) {
        const w = rowWidth(row)
        g.fillRect(cx, top + row, w / 2, 1)
      }
      // 零星的雪粒反光
      if (h % 3 === 0) g.fillStyle(C.snowSparkle, 1).fillRect(cx - 5 + ((h >>> 5) % 9), top + 4 + ((h >>> 9) % 6), 1, 1)
      // 雪堆的小鼓包
      if ((h >>> 11) % 5 === 0) g.fillStyle(C.snowShade, 1).fillRect(cx - 3 + ((h >>> 14) % 5), top + 9, 3, 1)
    }
  }

  private drawWet(tiles: GroundTile[]) {
    const g = this.wet.clear()
    g.fillStyle(C.wet, 1)
    for (const { x, y, kind } of tiles) {
      if (kind === 'river') continue
      const { cx, top } = tileTop(x, y)
      diamondRows(g, cx, top)
    }
  }

  private drawPools() {
    const g = this.pools.clear()
    for (const p of this.spots) {
      const { cx, top } = tileTop(p.x, p.y)
      const rows = PUDDLE_ROWS[p.size]
      const x0 = cx + p.dx
      const y0 = top + TILE_H / 2 - Math.floor(rows.length / 2) + p.dy
      rows.forEach((w, i) => {
        g.fillStyle(i >= rows.length - 2 ? C.puddleDeep : C.puddle, 1).fillRect(x0 - w / 2, y0 + i, w, 1)
      })
      // 左上沿映着天光
      g.fillStyle(C.puddleRim, 1).fillRect(x0 - rows[1] / 2 + 1, y0 + 1, Math.max(2, rows[1] / 3), 1)
    }
  }

  private drawRipples(time: number, raining: boolean) {
    const g = this.ripples.clear()
    if (!raining || this.level.rain < 0.6 || this.reduced) return
    for (const p of this.spots) {
      const wave = ripple(time, p.phase)
      if (!wave) continue
      const { cx, top } = tileTop(p.x, p.y)
      const r = Math.min(wave.r, p.size ? 6 : 4)
      const x = cx + p.dx
      const y = top + TILE_H / 2 + p.dy
      g.fillStyle(C.ripple, wave.alpha)
      g.fillRect(x - r, y, 1, 1).fillRect(x + r - 1, y, 1, 1)
      g.fillRect(x - r + 1, y - 1, Math.max(1, 2 * r - 2), 1)
      g.fillRect(x - r + 1, y + 1, Math.max(1, 2 * r - 2), 1)
    }
  }
}
