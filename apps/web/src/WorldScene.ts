// 大世界地图：一片海上摆着这一页的岛（每页 7 座），岛、礁石、帆船用世界地图专用的贴图，
// 岛上方立木牌写岛名，岛与岛之间画虚线航线。只负责绘制与把点击交给界面。
import Phaser from 'phaser'
import type { Layout } from './worldMap'

export interface WorldEntry {
  id: number
  name: string
}

export interface WorldFlags {
  here: number | null
  mine: number | null
  selected: number | null
}

const SEA = 0x0e6cbb
const SIGN_FONT = '"Fusion Pixel", monospace'
/** 岛的贴图：尺寸，以及木牌中心、木桩底端相对贴图左上角的位置。 */
const ISLES = [
  { key: 'isle1', w: 380, h: 302, sx: 156, sy: 5, post: 60 },
  { key: 'isle2', w: 370, h: 289, sx: 136, sy: 12, post: 68 },
  { key: 'isle3', w: 375, h: 293, sx: 151, sy: -10, post: 46 },
  { key: 'isle4', w: 334, h: 255, sx: 141, sy: -28, post: 28 },
  { key: 'isle5', w: 355, h: 282, sx: 159, sy: 0, post: 54 },
  { key: 'isle6', w: 314, h: 279, sx: 134, sy: -8, post: 44 },
] as const
const DECOR = ['rock1', 'rock2', 'boat1', 'boat2', 'boat3'] as const
/** 宽屏布局里的点缀（位置取自设计稿）。 */
const WIDE_DECOR: { key: (typeof DECOR)[number]; x: number; y: number; bob?: boolean }[] = [
  { key: 'rock1', x: 1445, y: 150 }, { key: 'rock2', x: 858, y: 940 },
  { key: 'boat3', x: 80, y: 450, bob: true }, { key: 'boat1', x: 952, y: 445, bob: true },
  { key: 'boat3', x: 1465, y: 455, bob: true }, { key: 'boat1', x: 78, y: 845, bob: true },
  { key: 'boat3', x: 700, y: 820, bob: true }, { key: 'boat1', x: 1108, y: 870, bob: true },
  { key: 'boat3', x: 1455, y: 885, bob: true }, { key: 'boat2', x: 455, y: 905, bob: true },
]
const TALL_DECOR: typeof WIDE_DECOR = [
  { key: 'rock1', x: 690, y: 90 }, { key: 'boat3', x: 410, y: 470, bob: true },
  { key: 'boat1', x: 420, y: 850, bob: true }, { key: 'boat2', x: 130, y: 1290, bob: true },
  { key: 'rock2', x: 710, y: 1440 },
]

interface Drawn {
  entry: WorldEntry
  art: (typeof ISLES)[number]
  x: number
  y: number
  glow: Phaser.GameObjects.Image
  image: Phaser.GameObjects.Image
  plate: Phaser.GameObjects.Graphics
  title: Phaser.GameObjects.Text
}

export class WorldScene extends Phaser.Scene {
  private ready = false
  private entries: WorldEntry[] = []
  private layout: Layout | null = null
  private flags: WorldFlags = { here: null, mine: null, selected: null }
  private drawn = new Map<number, Drawn>()
  private things: Phaser.GameObjects.GameObject[] = []
  private sea!: Phaser.GameObjects.Graphics
  private boats: { image: Phaser.GameObjects.Image; y: number }[] = []
  private press: { x: number; y: number; sx: number; sy: number } | null = null
  private dragging = false
  private pinch = 0

  private lastClick = { id: -1, at: 0 }

  constructor(
    private readonly onPick: (id: number | null) => void,
    /** 双击（或快速连点两下）一座岛：直接去参观。 */
    private readonly onVisit: (id: number) => void,
  ) {
    super('world')
  }

  preload() {
    for (const k of [...ISLES.map((i) => i.key), ...DECOR]) this.load.image(k, `/assets/world/${k}.png`)
    this.load.on('loaderror', (file: Phaser.Loader.File) => console.warn('素材加载失败：', file.key))
  }

  create() {
    const cam = this.cameras.main
    cam.setBackgroundColor(SEA)
    this.input.addPointer(1)
    this.sea = this.add.graphics().setDepth(0)
    this.input.on('wheel', (p: Phaser.Input.Pointer, _o: unknown, _dx: number, dy: number) => {
      this.zoomAt(p.x, p.y, cam.zoom * Math.exp(-dy * 0.0015))
    })
    this.input.on('pointerdown', (p: Phaser.Input.Pointer) => {
      this.press = { x: p.x, y: p.y, sx: cam.scrollX, sy: cam.scrollY }
      this.dragging = false
    })
    this.input.on('pointermove', (p: Phaser.Input.Pointer) => {
      const a = this.input.pointer1
      const b = this.input.pointer2
      if (a.isDown && b.isDown) {
        const d = Phaser.Math.Distance.Between(a.x, a.y, b.x, b.y)
        if (this.pinch > 0) this.zoomAt((a.x + b.x) / 2, (a.y + b.y) / 2, (cam.zoom * d) / this.pinch)
        this.pinch = d
        this.dragging = true
        return
      }
      this.pinch = 0
      if (!this.press || !p.isDown) return
      const dx = p.x - this.press.x
      const dy = p.y - this.press.y
      if (!this.dragging && Math.hypot(dx, dy) > 5) this.dragging = true
      if (this.dragging) cam.setScroll(this.press.sx - dx / cam.zoom, this.press.sy - dy / cam.zoom)
    })
    this.input.on('pointerup', (p: Phaser.Input.Pointer) => {
      const click = this.press && !this.dragging
      this.press = null
      this.dragging = false
      this.pinch = 0
      if (!click) return
      const w = cam.getWorldPoint(p.x, p.y)
      const id = this.hit(w.x, w.y)
      const now = this.time.now
      if (id != null && id === this.lastClick.id && now - this.lastClick.at < 400) {
        this.onVisit(id)
        return
      }
      this.lastClick = { id: id ?? -1, at: now }
      this.onPick(id)
    })
    this.input.on('pointerupoutside', () => {
      this.press = null
      this.dragging = false
    })
    this.scale.on('resize', () => this.applyFit())
    this.ready = true
    this.rebuild()
    void document.fonts?.load('12px "Fusion Pixel"').then(() => {
      if (this.sys.isActive()) this.rebuild()
    }).catch(() => {})
  }

  update(time: number) {
    if (!this.ready) return
    for (const { image, y } of this.boats) image.y = y + Math.round(3 * Math.sin(time / 650 + image.x / 90))
    const here = this.flags.here == null ? null : this.drawn.get(this.flags.here)
    if (here) here.glow.setAlpha(0.85 + 0.15 * Math.sin(time / 380))
  }

  /** 这一页的岛（按顺序落在布局的岛位上）。 */
  setPage(entries: WorldEntry[], layout: Layout) {
    this.entries = entries
    this.layout = layout
    if (this.ready) this.rebuild()
  }

  setFlags(flags: WorldFlags) {
    this.flags = flags
    if (this.ready) this.applyFlags()
  }

  /** 以视口点 (px, py) 为中心缩放：缩放前后该点下的世界坐标不变。 */
  private zoomAt(px: number, py: number, next: number) {
    const cam = this.cameras.main
    const before = cam.getWorldPoint(px, py)
    cam.setZoom(Phaser.Math.Clamp(next, 0.15, 2.5))
    cam.preRender()
    const after = cam.getWorldPoint(px, py)
    cam.scrollX += before.x - after.x
    cam.scrollY += before.y - after.y
  }

  /** 整页放进视口，顶上让出顶栏。 */
  private applyFit() {
    const l = this.layout
    if (!l) return
    const cam = this.cameras.main
    const top = cam.width < 860 ? 120 : 60
    const z = Math.min(cam.width / l.w, (cam.height - top - 50) / (l.h - 110))
    // 岛用固定的几档大小（不随窗口连续缩放）：取放得下整页的最大一档，像素才清晰
    cam.setZoom([1, 0.75, 0.5, 0.4].find((step) => step <= z) ?? Math.max(z, 0.15))
    cam.centerOn(l.w / 2, l.h / 2 + 55 - (top - 50) / 2 / cam.zoom)
  }

  /** 点到哪座岛：岛身（椭圆）或木牌。 */
  private hit(wx: number, wy: number): number | null {
    for (const d of this.drawn.values()) {
      if (((wx - d.x) / (d.art.w / 2)) ** 2 + ((wy - d.y) / (d.art.h / 2)) ** 2 < 1) return d.entry.id
      const sx = d.x - d.art.w / 2 + d.art.sx
      const sy = d.y - d.art.h / 2 + d.art.sy
      if (Math.abs(wx - sx) < d.title.width / 2 + 20 && Math.abs(wy - sy) < 34) return d.entry.id
    }
    return null
  }

  private rebuild() {
    this.things.forEach((t) => t.destroy())
    this.things = []
    this.drawn.clear()
    this.boats = []
    const l = this.layout
    if (!l) return
    this.drawSea(l)
    this.entries.forEach((e, i) => {
      const slot = l.slots[i]
      if (slot && this.textures.exists(ISLES[e.id % ISLES.length].key)) this.drawn.set(e.id, this.drawIsland(e, slot.x, slot.y))
    })
    this.applyFlags()
    this.applyFit()
  }

  /** 海面：浪花、岛之间的虚线航线、礁石和帆船。 */
  private drawSea(l: Layout) {
    const g = this.sea
    g.clear()
    let seed = 11
    const rnd = () => (seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) / 4294967296
    g.fillStyle(0xffffff, 0.9)
    for (let i = 0; i < 70; i++) {
      const x = Math.round(rnd() * (l.w + 900) - 450)
      const y = Math.round(rnd() * (l.h + 700) - 350)
      // 一道小浪：︶︶
      g.fillRect(x, y + 3, 3, 3).fillRect(x + 3, y, 6, 3).fillRect(x + 9, y + 3, 6, 3)
      g.fillRect(x + 15, y, 6, 3).fillRect(x + 21, y + 3, 3, 3)
    }
    l.routes.forEach(([i, j], n) => {
      if (i >= this.entries.length || j >= this.entries.length) return
      const a = l.slots[i]
      const b = l.slots[j]
      const len = Math.hypot(b.x - a.x, b.y - a.y)
      const bend = ((n * 37) % 81) - 40
      const mx = (a.x + b.x) / 2 - ((b.y - a.y) / len) * bend
      const my = (a.y + b.y) / 2 + ((b.x - a.x) / len) * bend
      g.fillStyle(0xcfeeff, 0.95)
      const steps = Math.floor(len / 11)
      for (let s = 0; s <= steps; s += 2) {
        const k = s / steps
        const x = (1 - k) ** 2 * a.x + 2 * (1 - k) * k * mx + k ** 2 * b.x
        const y = (1 - k) ** 2 * a.y + 2 * (1 - k) * k * my + k ** 2 * b.y
        g.fillRect(Math.round(x) - 4, Math.round(y) - 2, 8, 5)
      }
    })
    for (const d of l.w > l.h ? WIDE_DECOR : TALL_DECOR) {
      if (!this.textures.exists(d.key)) continue
      // 点缀的位置按 1536 宽的设计稿给出，宽屏布局更宽，横向等比拉开
      const img = this.add.image(l.w > l.h ? Math.round((d.x * l.w) / 1536) : d.x, d.y, d.key).setDepth(1)
      this.things.push(img)
      if (d.bob) this.boats.push({ image: img, y: d.y })
    }
  }

  private drawIsland(e: WorldEntry, x: number, y: number): Drawn {
    const art = ISLES[e.id % ISLES.length]
    const depth = 10 + y / 1000
    // 光圈：同一张贴图涂成纯色、放大一点垫在下面
    const glow = this.add.image(x, y, art.key).setScale(1.1).setDepth(depth).setVisible(false)
    const image = this.add.image(x, y, art.key).setDepth(depth + 0.001)
    const sx = x - art.w / 2 + art.sx
    const sy = y - art.h / 2 + art.sy
    const plate = this.add.graphics().setPosition(sx, sy).setDepth(depth + 0.002)
    const title = this.add
      .text(sx, sy - 1, e.name, { fontFamily: SIGN_FONT, fontSize: '26px', color: '#4a2a12' })
      .setOrigin(0.5, 0.5)
      .setResolution(2)
      .setDepth(depth + 0.003)
    this.things.push(glow, image, plate, title)
    return { entry: e, art, x, y, glow, image, plate, title }
  }

  private applyFlags() {
    const { here, mine, selected } = this.flags
    for (const d of this.drawn.values()) {
      const id = d.entry.id
      const hot = id === here
      const sel = id === selected
      d.glow.setVisible(hot || sel).setAlpha(1)
      if (hot || sel) d.glow.setTintFill(hot ? 0xffb300 : 0xffffff)
      d.title.setText((id === mine ? '🏠 ' : '') + d.entry.name)
      const w = Math.max(118, Math.ceil(d.title.width) + 30)
      const h = 52
      const p = d.plate
      p.clear()
      // 木桩：从木牌撑到岛上
      const post = d.art.post - d.art.sy
      p.fillStyle(0x3b2414, 1).fillRect(-8, h / 2, 16, post - h / 2)
      p.fillStyle(0x9a6a3a, 1).fillRect(-4, h / 2, 8, post - h / 2 - 3)
      // 木牌：深色描边、木色板面、上亮下暗、四角铆钉
      p.fillStyle(0x3b2414, 1).fillRect(-w / 2 - 4, -h / 2 - 4, w + 8, h + 8)
      p.fillStyle(hot ? 0xf2a445 : 0xd9a066, 1).fillRect(-w / 2, -h / 2, w, h)
      p.fillStyle(hot ? 0xffd596 : 0xf3cf98, 1).fillRect(-w / 2 + 4, -h / 2 + 4, w - 8, h - 8)
      p.fillStyle(hot ? 0xc2701e : 0xa8703c, 1).fillRect(-w / 2, h / 2 - 5, w, 5)
      p.fillStyle(0x6b4423, 1)
      for (const [cx, cy] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) p.fillRect(cx * (w / 2 - 7) - 2, cy * (h / 2 - 8) - 2, 4, 4)
      if (sel) p.lineStyle(4, 0xffffff, 1).strokeRect(-w / 2 - 8, -h / 2 - 8, w + 16, h + 16)
    }
  }
}
