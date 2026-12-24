import { tint } from './design'
import type { Island } from './api'
// 岛屿地图。只负责绘制与把点击交给界面，不做任何规则判断。
import Phaser from 'phaser'
import type { Building, Kind } from './api'
import { paintBuilding, type Painter } from './buildingArt'
import { FOCUS_Y, ORIGIN_X, TILE_H, WORLD_H, WORLD_W, pickZoom, tileToScreen, viewToTile } from './iso'
import { shouldRefocus } from './focus'
import { HARBOR_ART, moorings } from './harbor'
import { ResidentLayer } from './ResidentLayer'
import { RESIDENTS } from './residents'
import { shortLabel } from './labels'
import { topmostAt } from './pick'
import { rocketOffset, rocketPose } from './rocket'
import { SceneryLayer } from './SceneryLayer'
import { WonderLayer } from './WonderLayer'
import { GroundWeatherLayer } from './GroundWeatherLayer'
import type { Weather } from './weather'
import { PRELOAD_KINDS, anchorOf, spriteKeyFor, spriteUrl } from './sprites'
import { drawTerrain, rowWidth, tileTop } from './terrainArt'
import { type SceneWonder, blockedTiles } from './wonders'
import { type ArtifactSign, FORMAT_ICON } from './artifacts'
import { t } from './i18n'

export interface SceneView {
  replaying: boolean
  inStock: boolean
  npcSaleSeq?: number
  paving?: Island['paving']
  tones?: Island['tones']
  designing?: string
  selected?: string
  terrain: string[]
  buildings: Building[]
  /** 计划中、尚未确认的建筑，半透明显示 */
  draft: Building[]
  /** 当前选中的建造工具；访客或未选工具时为 null */
  tool: Kind | null
  /** 预览出错的地块 */
  errorTile: { x: number; y: number } | null
  /** 当前显示的岛；换岛时地图重新对焦 */
  islandId: number | null
  /** 岛上的奇观（含预览）。 */
  wonders?: SceneWonder[]
  /** 工作室上的作品牌（回放中为空）。 */
  artifacts?: ArtifactSign[]
  /** 随机点缀的种子；不给就用岛的编号（演示岛每次重播都换编号，所以要单独给一个固定的）。 */
  scenerySeed?: number
  /** 另外不放点缀的地块（演示岛自己画的小径，不在 paving 里）。 */
  sceneryFree?: { x: number; y: number }[]
}

/** 牌子在世界坐标里的可点区域。 */
interface SignHit {
  x0: number
  y0: number
  x1: number
  y1: number
  draft: boolean
}

export class IslandScene extends Phaser.Scene {
  private residents = new ResidentLayer(this)
  private scenery = new SceneryLayer(this)
  private wonderLayer = new WonderLayer(this)
  private groundWeather = new GroundWeatherLayer(this)
  /** 场景建好之前就收到的天气，建好后补上。 */
  private sky: Weather = 'sun'
  private view: SceneView = { replaying: false, inStock: false, terrain: [], buildings: [], draft: [], tool: null, errorTile: null, islandId: null }
  private ground!: Phaser.GameObjects.Graphics
  private objects!: Phaser.GameObjects.Graphics
  private hoverLayer!: Phaser.GameObjects.Graphics
  /** 店名牌：文字和它底下的圆角牌 */
  private labels: (Phaser.GameObjects.Text | Phaser.GameObjects.Graphics)[] = []
  private boats: { image: Phaser.GameObjects.Image; y: number }[] = []
  private accents: { kind: Kind; g: Phaser.GameObjects.Graphics }[] = []
  private sprites: Phaser.GameObjects.Image[] = []
  /** 建筑贴图所在的格子；船这类不在格子上的没有。 */
  private spriteTiles = new Map<Phaser.GameObjects.Image, { x: number; y: number }>()
  /** 发射台上的火箭：image 是箭体，g 画尾焰与烟；(x, y) 是箭体立在台上时的位置 */
  private rockets: { image: Phaser.GameObjects.Image; g: Phaser.GameObjects.Graphics; x: number; y: number; depth: number; offset: number }[] = []
  /** 成功加载的建筑贴图键；加载失败的种类回退到代码绘制 */
  private loadedSprites = new Set<string>()
  private hover: { x: number; y: number } | null = null
  private ready = false
  private animKey = ''
  private focused = false
  private lastIslandId: number | null = null
  private dragging = false
  private press: { x: number; y: number; sx: number; sy: number } | null = null
  private signs: Phaser.GameObjects.Container[] = []
  private signHits: SignHit[] = []

  constructor(
    private readonly onTile: (x: number, y: number) => void,
    /** 点了作品牌；draft 为岛主的「待预览」气泡。 */
    private readonly onArtifact: (draft: boolean) => void = () => {},
  ) {
    super('island')
  }

  /** 牌子可点：建造、改造、回放时让出地图输入。 */
  private signsLive(): boolean {
    return !this.view.replaying && !this.view.tool && !this.view.designing
  }

  private signAt(wx: number, wy: number): SignHit | null {
    if (!this.signsLive()) return null
    // 后画的在上面：倒序找
    for (let i = this.signHits.length - 1; i >= 0; i--) {
      const h = this.signHits[i]
      if (wx >= h.x0 && wx <= h.x1 && wy >= h.y0 && wy <= h.y1) return h
    }
    return null
  }

  /** 这一点上看得见的奇观或建筑，以及它所在的格子。建造、改造时地图要按地块用，不判断。 */
  private seenAt(wx: number, wy: number): { x: number; y: number; depth: number; wonder: boolean } | null {
    if (this.view.tool || this.view.designing) return null
    const hit = topmostAt([...this.sprites, ...this.wonderLayer.pickable()], wx, wy, (image, px, py) =>
      (this.textures.getPixelAlpha(px, py, image.texture.key, image.frame.name) ?? 0) > 0)
    if (!hit) return null
    const piece = this.wonderLayer.tileOf(hit)
    const tile = piece ?? this.spriteTiles.get(hit)
    return tile ? { ...tile, depth: hit.depth, wonder: !!piece } : null
  }

  preload() {
    for (const art of HARBOR_ART) this.load.image(art, `/assets/sprites/${art}.png`)
    this.load.image('rocket', '/assets/sprites/rocket.png')
    SceneryLayer.preload(this)
    for (const role of RESIDENTS) this.load.image(`person-${role}`, `/assets/people/${role}.png`)
    for (const k of PRELOAD_KINDS) this.load.image(`sprite-${k}`, spriteUrl(k))
    // 失败的文件不会进入纹理表，下面 create 里据此得到已加载集合
    this.load.on('loaderror', (file: Phaser.Loader.File) => console.warn('素材加载失败：', file.key))
  }

  create() {
    for (const k of PRELOAD_KINDS) if (this.textures.exists(`sprite-${k}`)) this.loadedSprites.add(`sprite-${k}`)
    this.ground = this.add.graphics()
    this.objects = this.add.graphics()
    this.hoverLayer = this.add.graphics()
    this.ground.setDepth(0)
    this.objects.setDepth(1)
    this.hoverLayer.setDepth(5000)
    const cam = this.cameras.main
    cam.setBackgroundColor(0x0e6cbb)
    cam.roundPixels = true
    cam.setBounds(0, 0, WORLD_W, WORLD_H)
    cam.setZoom(pickZoom(this.scale.width, this.scale.height))
    cam.centerOn(ORIGIN_X, FOCUS_Y)
    this.scale.on('resize', this.onResize, this)
    this.events.once('shutdown', () => this.scale.off('resize', this.onResize, this))
    this.input.on('pointermove', (p: Phaser.Input.Pointer) => {
      if (this.press && p.isDown) {
        const dx = p.x - this.press.x
        const dy = p.y - this.press.y
        if (!this.dragging && Math.hypot(dx, dy) > 4) this.dragging = true
        if (this.dragging) {
          cam.setScroll(Math.round(this.press.sx - dx / cam.zoom), Math.round(this.press.sy - dy / cam.zoom))
        }
      }
      this.hover = this.dragging ? null : viewToTile(p.x, p.y, cam)
      const w = cam.getWorldPoint(p.x, p.y)
      this.input.setDefaultCursor(!this.dragging && (this.signAt(w.x, w.y) || this.seenAt(w.x, w.y)?.wonder) ? 'pointer' : '')
      this.drawHover()
    })
    this.input.on('pointerout', () => {
      this.hover = null
      this.drawHover()
    })
    this.input.on('pointerdown', (p: Phaser.Input.Pointer) => {
      this.press = { x: p.x, y: p.y, sx: cam.scrollX, sy: cam.scrollY }
      this.dragging = false
    })
    const release = (p: Phaser.Input.Pointer) => {
      const wasClick = this.press && !this.dragging
      this.press = null
      this.dragging = false
      if (!wasClick) return
      const point = cam.getWorldPoint(p.x, p.y)
      // 点中作品牌就只打开作品，不再落到地块或居民上
      const sign = this.signAt(point.x, point.y)
      if (sign) {
        this.input.setDefaultCursor('')
        this.onArtifact(sign.draft)
        return
      }
      // 贴图比格子高得多：点到看得见的哪件就算哪件，不看它背后的地块
      const seen = this.seenAt(point.x, point.y)
      if (!this.view.tool && !this.view.designing && this.residents.click(point.x, point.y, seen?.wonder ? seen.depth : undefined)) return
      const t = seen ?? viewToTile(p.x, p.y, cam)
      if (t) this.onTile(t.x, t.y)
    }
    this.input.on('pointerup', release)
    this.input.on('pointerupoutside', () => {
      this.press = null
      this.dragging = false
    })
    this.groundWeather.create()
    this.groundWeather.setWeather(this.sky)
    this.ready = true
    this.redraw()
    // 字体按需加载：加载完再重绘，地图标签才不会停在回退字体
    void document.fonts?.load('12px "Fusion Pixel"').then(() => {
      if (this.sys.isActive()) this.redraw()
    }).catch(() => {})
  }

  /** 视口变化只重选缩放档位，不动用户的平移位置。 */
  private onResize() {
    this.cameras.main.setZoom(pickZoom(this.scale.width, this.scale.height))
    // 宽窄切换时作品牌在「图标 + 短标题」与「只有图标」之间切换
    if (this.ready && this.view.artifacts?.length) this.drawObjects()
  }

  /** 第一次拿到地形、或换岛后对准商店（没有则岛心）；同岛更新不再回中，保留玩家的平移。 */
  private focusOnce() {
    if (!this.view.terrain.length) return
    if (shouldRefocus(this.lastIslandId, this.view.islandId)) this.focused = false
    this.lastIslandId = this.view.islandId
    if (this.focused) return
    this.focused = true
    const shop = this.view.buildings.find((b) => b.kind === 'shop')
    if (shop) {
      const { sx, sy } = tileToScreen(shop.x, shop.y)
      this.cameras.main.centerOn(sx, sy)
    } else {
      this.cameras.main.centerOn(ORIGIN_X, FOCUS_Y)
    }
  }

  /** 当前天气：地面跟着积雪、积水。只影响画面。 */
  setWeather(sky: Weather) {
    this.sky = sky
    if (this.ready) this.groundWeather.setWeather(sky)
  }

  setView(view: SceneView) {
    this.view = view
    if (this.ready) this.redraw()
  }

  update(time: number, delta: number) {
    if (!this.ready) return
    this.residents.update(delta)
    this.scenery.update(time)
    this.groundWeather.update(time)
    if (!this.view.replaying) {
      for (const { image, y } of this.boats) {
        image.y = y + Math.round(1.3 * Math.sin(time / 650 + image.x / 40))
      }
      for (const r of this.rockets) {
        const pose = rocketPose(time, r.offset)
        const x = r.x + pose.shake
        const y = r.y - pose.lift
        r.image.setPosition(x, y).setAlpha(pose.alpha).setDepth(pose.lift ? 4000 : r.depth)
        r.g.clear().setDepth(pose.lift ? 4000.1 : r.depth + 0.1)
        if (pose.flame > 0 && pose.alpha > 0) {
          // 尾焰：外橙内黄，长度随强度并逐帧闪动
          const len = Math.round(pose.flame * (5 + (Math.floor(time / 70) % 3)))
          r.g.fillStyle(0xff8a2a, pose.alpha).fillRect(x - 2, y - 1, 4, len)
          r.g.fillStyle(0xffe27a, pose.alpha).fillRect(x - 1, y - 1, 2, Math.max(1, len - 2))
        }
        if (pose.smoke > 0) {
          // 发射台上的烟：向两侧铺开、慢慢变淡
          const spread = pose.phase === 'landed' || pose.phase === 'ascent' ? 1 - pose.smoke : pose.smoke
          const w = Math.round(3 + spread * 7)
          const puff = Math.floor(time / 140) % 2
          r.g.fillStyle(0xf3efe6, 0.85 * pose.smoke)
            .fillRect(r.x - w - 2, r.y - 3 - puff, 4, 3)
            .fillRect(r.x + w - 2, r.y - 3 + puff - 1, 4, 3)
          r.g.fillStyle(0xcfc9be, 0.7 * pose.smoke)
            .fillRect(r.x - w + 1, r.y - 1, 3, 2)
            .fillRect(r.x + w - 4, r.y - 1, 3, 2)
        } else if (pose.phase === 'idle' && Math.floor((time + r.offset) / 400) % 9 === 0) {
          // 待命：底部偶尔冒一点白汽
          r.g.fillStyle(0xf3efe6, 0.7).fillRect(r.x + 3, r.y - 4, 2, 2)
        }
      }
      for (const { kind, g } of this.accents) {
        g.clear()
        if (kind === 'lighthouse') {
          const glow = (1 + Math.cos(time / 520)) / 2
          g.fillStyle(0xffdb64, glow * 0.25).fillCircle(0, -25, 8)
          g.fillStyle(0xfffbc3, glow).fillRect(-3, -27, 6, 4)
        } else if (kind === 'fountain') {
          const y = Math.floor(time / 95) % 6
          g.fillStyle(0xdfffff).fillRect(-3, -19 + y, 1, 2).fillRect(3, -18 + (y + 3) % 6, 1, 2)
          g.fillStyle(0x87f6ea).fillRect(5, -6 + y, 1, 2).fillRect(-6, -6 + (y + 2) % 6, 1, 2)
        } else {
          const phase = ((time + g.x * 17) % 4300) / 4300
          const x = Math.round(7 + Math.sin(phase * 11) * 4)
          const y = Math.round(-19 + phase * 22)
          g.fillStyle(0xac421b, 1 - phase ** 5).fillRect(x, y, 3, 1)
          g.fillStyle(0xffaf35, 1 - phase ** 5).fillRect(x + 1, y - 1, 1, 1)
        }
      }
    }
    // 水面动画：亮纹与闪光换相位时才重画地形
    const key = `${Math.floor(time / 300)}:${Math.floor(time / 400)}`
    if (key !== this.animKey) {
      this.animKey = key
      drawTerrain(this.ground, this.view.terrain, time, this.view.paving)
    }
  }

  private tile(x: number, y: number): string {
    return this.view.terrain[y]?.[x] ?? '~'
  }

  private occupied(x: number, y: number): boolean {
    return [...this.view.buildings, ...this.view.draft, ...blockedTiles(this.view.wonders ?? [])]
      .some((b) => b.x === x && b.y === y)
  }

  private redraw() {
    this.focusOnce()
    this.animKey = ''
    drawTerrain(this.ground, this.view.terrain, this.time.now, this.view.paving)
    this.drawObjects()
    // 奇观单独一层，不跟着 drawObjects 整体重画
    this.wonderLayer.sync(this.view)
    this.drawHover()
  }

  private drawObjects() {
    const g = this.objects
    g.clear()
    this.labels.forEach((l) => l.destroy())
    this.labels = []
    this.sprites.forEach((i) => i.destroy())
    this.sprites = []
    this.spriteTiles.clear()
    this.boats = []
    moorings(this.view.terrain, this.view.buildings).forEach(({ sx, sy }, i) => {
      const key = i ? 'rowboat' : 'sailboat'
      if (!this.textures.exists(key)) return
      const boat = this.add.image(sx, sy, key).setOrigin(0.5, 40 / 48).setDepth(1)
      this.sprites.push(boat)
      this.boats.push({ image: boat, y: sy })
      if (i && this.textures.exists('gull')) {
        const gull = this.add.image(sx + 5, sy - 10, 'gull').setOrigin(0.5, 42 / 48).setDepth(2)
        this.sprites.push(gull)
        this.boats.push({ image: gull, y: gull.y })
      }
    })
    this.accents.forEach(a => a.g.destroy())
    this.accents = []
    this.rockets.forEach(r => r.g.destroy())
    this.rockets = []
    const all = [
      ...this.view.buildings.map((b) => ({ b, alpha: 1 })),
      ...this.view.draft.map((b) => ({ b, alpha: 0.5 })),
    ].sort((p, q) => p.b.x + p.b.y - (q.b.x + q.b.y))
    /** 已建建筑的顶端（名字牌之上），作品牌挂在这里。 */
    const tops = new Map<string, number>()
    for (const { b, alpha } of all) {
      const { cx, top } = tileTop(b.x, b.y)
      const key = spriteKeyFor(b.kind, this.loadedSprites)
      let labelY = top - 14
      if (key) {
        // 贴图底座中心（锚点）落在地块中心，坐标取整以配合 roundPixels
        const a = anchorOf(b.kind)
        const px = Math.round(cx)
        const py = Math.round(top + TILE_H / 2)
        const img = this.add.image(px, py, key)
        img.setOrigin(a.x / img.width, a.y / img.height).setAlpha(alpha)
        const tone = this.view.tones?.[`${b.x},${b.y}`]
        if (tone) img.setTint(tint[tone])
        img.setDepth(10 + b.x + b.y)
        this.sprites.push(img)
        this.spriteTiles.set(img, { x: b.x, y: b.y })
        if (b.kind === 'launchpad' && this.textures.exists('rocket')) {
          // 箭体是单独一张图，立在发射台中心；回放或草稿时静止不动
          const rocket = this.add.image(px + 1, py + 1, 'rocket').setOrigin(0.5, 1).setAlpha(alpha).setDepth(img.depth + 0.05)
          if (tone) rocket.setTint(tint[tone])
          this.sprites.push(rocket)
          if (alpha === 1) {
            const g = this.add.graphics().setDepth(rocket.depth + 0.1)
            this.rockets.push({ image: rocket, g, x: px + 1, y: py + 1, depth: rocket.depth, offset: rocketOffset(b.x, b.y) })
          }
        }
        if (alpha === 1 && (b.kind === 'maple' || b.kind === 'fountain' || b.kind === 'lighthouse')) {
          const g = this.add.graphics().setPosition(px, py).setDepth(img.depth + 0.1)
          this.accents.push({ kind: b.kind, g })
        }
        labelY = py - a.y + 8 - 2
      } else {
        paintBuilding(graphicsPainter(g, alpha), b.kind, cx, top)
      }
      if (b.name) {
        // 店名牌：深色圆角牌上写浅色字，和作品牌一个形状
        const px = Math.round(cx)
        const label = this.add
          .text(px, labelY - 1, shortLabel(b.name), { fontFamily: '"Fusion Pixel", monospace', fontSize: '12px', color: '#fff8e8' })
          .setOrigin(0.5, 1)
          .setAlpha(alpha)
        const w = Math.ceil(label.width) + 8
        const h = Math.ceil(label.height) + 2
        // 每块牌子各占一层（底牌在下、字在上），靠前的建筑后画，整块盖住后面的牌子
        const z = 6000 + this.labels.length * 0.001
        label.setDepth(z + 0.0005)
        const plate = this.add.graphics().setAlpha(alpha).setDepth(z)
        plate.fillStyle(0x3b2414, 0.85).fillRoundedRect(px - Math.ceil(w / 2), labelY - h, w, h, 4)
        this.labels.push(plate, label)
      }
      if (alpha === 1) tops.set(`${b.x},${b.y}`, b.name ? labelY - 18 : labelY)
    }
    this.drawSigns(tops)
    this.residents.sync(this.view)
    this.scenery.sync(this.view)
    this.groundWeather.sync(this.view)
    if (this.view.errorTile) {
      const { x, y } = this.view.errorTile
      pixelCross(g, x, y, 0xd0342c)
    }
  }

  /**
   * 作品牌：带小箭头的圆角牌，类型图标 + 短标题（完整标题在作品卡里）。草稿牌写「待预览」。
   * 窄屏只留图标。同一栋上的多块牌子往上叠。
   */
  private drawSigns(tops: Map<string, number>) {
    this.signs.forEach((s) => s.destroy())
    this.signs = []
    this.signHits = []
    const live = this.signsLive()
    const narrow = this.scale.width < 520
    const stack = new Map<string, number>()
    for (const s of this.view.artifacts ?? []) {
      const key = `${s.x},${s.y}`
      const base = tops.get(key)
      if (base === undefined) continue
      const { cx } = tileTop(s.x, s.y)
      const y = Math.round(base - (stack.get(key) ?? 0))
      const icon = FORMAT_ICON[s.format]
      const str = s.draft ? `${icon} ${t('artifacts.pendingSign')}` : narrow ? icon : `${icon} ${s.label}`
      const fill = s.draft ? 0xffe08a : 0xfff3d6
      const text = this.add
        .text(0, -6, str, { fontFamily: '"Fusion Pixel", monospace', fontSize: '12px', color: '#3b2414' })
        .setOrigin(0.5, 1)
      const w = Math.ceil(text.width) + 10
      const h = Math.ceil(text.height) + 4
      const top = -6 - h + 2
      const g = this.add.graphics()
      g.fillStyle(fill, 1).fillRoundedRect(-w / 2, top, w, h, 4)
      g.lineStyle(1, 0x3b2414, 1).strokeRoundedRect(-w / 2, top, w, h, 4)
      g.fillStyle(fill, 1).fillTriangle(-4, -5, 4, -5, 0, 0)
      g.lineStyle(1, 0x3b2414, 1).lineBetween(-4, -4, 0, 0).lineBetween(4, -4, 0, 0)
      const px = Math.round(cx)
      const sign = this.add.container(px, y, [g, text]).setDepth(6100 + (s.draft ? 1 : 0)).setAlpha(live ? 1 : 0.6)
      this.signs.push(sign)
      // 可点区域放宽几像素，方便触摸
      this.signHits.push({ x0: px - w / 2 - 3, x1: px + w / 2 + 3, y0: y + top - 3, y1: y + 2, draft: s.draft })
      stack.set(key, (stack.get(key) ?? 0) + h + 6)
    }
  }

  /** 可建：1 像素白色实线框；不可建：虚线框加叉。形状不同，不只靠颜色区分。 */
  private drawHover() {
    const g = this.hoverLayer
    if (!g) return
    g.clear()
    const h = this.hover
    const mode = this.view.designing
    if (!h || (!this.view.tool && (!mode || mode === 'rename'))) return
    const occupied = this.occupied(h.x, h.y)
    // 奇观脚下只能铺地：不能建造、挖河、搬过去，它本身也不能像建筑那样换色、拆除
    const wonder = blockedTiles(this.view.wonders ?? []).some((c) => c.x === h.x && c.y === h.y)
    const ok = mode === 'river' ? this.tile(h.x, h.y) !== '~' && !occupied
      : this.tile(h.x, h.y) === '.' && (mode === 'pave' || (!wonder && ((mode === 'move' && !!this.view.selected)
      || (mode ? occupied : !occupied))))
    const { cx, top } = tileTop(h.x, h.y)
    g.fillStyle(ok ? 0xffffff : 0x2b2b2b, 1)
    for (let row = 0; row < TILE_H; row++) {
      if (!ok && row % 2) continue
      const w = rowWidth(row)
      g.fillRect(cx - w / 2, top + row, 1, 1)
      g.fillRect(cx + w / 2 - 1, top + row, 1, 1)
    }
    if (!ok) pixelCross(g, h.x, h.y, 0x2b2b2b)
  }
}

function graphicsPainter(g: Phaser.GameObjects.Graphics, alpha: number): Painter {
  return {
    fill: (color, a) => void g.fillStyle(color, a * alpha),
    rect: (x, y, w, h) => void g.fillRect(x, y, w, h),
  }
}

/** 地块中央的 1 像素斜叉。 */
function pixelCross(g: Phaser.GameObjects.Graphics, x: number, y: number, color: number) {
  const { cx, top } = tileTop(x, y)
  g.fillStyle(color, 1)
  for (let i = 0; i < 6; i++) {
    const dy = top + 2 + Math.floor(i / 2)
    g.fillRect(cx - 3 + i, dy, 1, 1)
    g.fillRect(cx + 2 - i, dy, 1, 1)
  }
}

