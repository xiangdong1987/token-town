import type Phaser from 'phaser'
import type { SceneView } from './IslandScene'
import { drawVisit } from './visitArt'
import { walkTexture } from './residentArt'
import { greet, Walks, type Walker } from './walking'
import { blockedTiles } from './wonders'

type Actor = {
  w: Walker
  image: Phaser.GameObjects.Image
  props: Phaser.GameObjects.Graphics
  shadow: Phaser.GameObjects.Ellipse
}

export class ResidentLayer {
  private walks?: Walks
  private actors: Actor[] = []
  private layout = ''
  private bubble?: Phaser.GameObjects.Text
  private background?: Phaser.GameObjects.Graphics
  private speaker?: Walker
  private paused = false
  private lastSale?: number

  constructor(private scene: Phaser.Scene) {}

  sync(view: SceneView) {
    const { terrain, buildings, draft, islandId, replaying } = view
    this.paused = replaying
    // 刷新价格、库存或选中工具时保留居民位置。
    const blocked = blockedTiles(view.wonders ?? [])
    const layout = JSON.stringify([islandId, replaying, terrain, blocked, ...[buildings, draft].map(
      list => list.map(b => [b.kind, b.x, b.y]))])
    if (this.walks && layout === this.layout) {
      // 正式游戏只为服务端确认的成交播放一次取货，演示岛保留模拟购物。
      if (view.npcSaleSeq && view.npcSaleSeq !== this.lastSale) this.walks.pickup = true
      this.lastSale = view.npcSaleSeq
      this.walks.inStock = view.npcSaleSeq == null && view.inStock
      return
    }
    this.layout = layout
    this.background?.destroy()
    this.background = undefined
    this.bubble?.destroy()
    this.bubble = this.speaker = undefined
    for (const a of this.actors) {
      a.props.destroy()
      a.image.destroy()
      a.shadow.destroy()
    }
    this.walks = new Walks(terrain, buildings, draft, blocked)
    this.lastSale = view.npcSaleSeq
    this.walks.inStock = view.npcSaleSeq == null && view.inStock
    this.actors = []
    for (const w of this.walks.people) {
      if (!this.scene.textures.exists('person-' + w.role)) continue
      const key = walkTexture(this.scene.textures, w.role)
      const image = this.scene.add.image(0, 0, key, 0).setOrigin(0.5, 31 / 32).setDisplaySize(20, 20)
      const shadow = this.scene.add.ellipse(0, 0, 12, 4, 0x482d25, 0.25).setDepth(2)
      this.actors.push({ w, image, shadow, props: this.scene.add.graphics() })
    }
    this.update(0)
  }

  /** above：只算画在这个深度之上的居民，被挡住的点不到。 */
  click(x: number, y: number, above = -Infinity) {
    if (this.paused) return false
    const hits = this.actors.filter(a => a.image.alpha > 0.5 && a.image.depth > above && a.image.getBounds().contains(x, y))
    const hit = hits.sort((a, b) => b.image.depth - a.image.depth)[0]
    if (!hit) return false
    greet(hit.w)
    this.speaker = hit.w
    return true
  }

  update(delta: number) {
    if (!this.paused) this.walks?.update(Math.min(100, delta))
    if (!this.speaker?.speech) this.speaker = this.actors.find(a => a.w.speech)?.w
    if (!this.speaker) {
      this.bubble?.setVisible(false)
      this.background?.setVisible(false)
    }
    for (const { w, image, shadow, props } of this.actors) {
      const pose = drawVisit(w, props.clear())
      image.setPosition(pose.sx, pose.sy).setDepth(pose.depth).setFlipX(pose.flip).setAlpha(pose.alpha)
      if (Number(image.frame.name) !== pose.frame) image.setFrame(pose.frame)
      props.setDepth(pose.depth + 0.01)
      shadow.setPosition(image.x, image.y).setVisible(pose.shadow)
      if (w !== this.speaker) continue
      this.showBubble(w.speech, image.x, image.y)
    }
  }

  private showBubble(message: string, x: number, y: number) {
    this.background ??= this.scene.add.graphics().setDepth(6099)
    this.bubble ??= this.scene.add.text(0, 0, '', {
      fontFamily: '"Fusion Pixel", monospace', fontSize: '12px', color: '#432818',
      padding: { x: 8, y: 5 }, align: 'center',
    }).setDepth(6100)
    const camera = this.scene.cameras.main
    const bounds = camera.worldView
    // 放大地图时保持文字清晰，窄屏上为气泡两侧留出空间。
    const box = this.bubble.setText(message).setVisible(true)
    const scale = Math.min(1, 2 / camera.zoom, (bounds.width - 6) / box.width)
    if (scale <= 0) return
    box.setScale(scale)
    const width = box.width * scale
    const height = box.height * scale
    const left = Math.max(bounds.left + 3, Math.min(x - width / 2, bounds.right - width - 3))
    const below = y - 22 - height - 7 * scale < bounds.top
    const top = below ? y + 2 + 7 * scale : y - 22 - height - 7 * scale
    box.setPosition(left, top)
    const g = this.background.clear().setVisible(true).setPosition(left, top).setScale(scale)
    // 气泡贴边时只移动箭头根部，尖端仍朝向人物。
    const tip = (x - left) / scale
    const base = Math.max(12, Math.min(tip, box.width - 12))
    const edge = below ? 0 : box.height
    const dir = below ? -1 : 1
    const fill = (color: number, inset: number, offset: number, alpha = 1) => {
      g.fillStyle(color, alpha)
      g.fillRoundedRect(inset, inset + offset, box.width - inset * 2, box.height - inset * 2, 8 - inset)
      const half = 6 - inset
      const root = edge + offset - dir * 2
      g.fillTriangle(base - half, root, base + half, root, tip, edge + offset + dir * (7 - inset * 1.5))
    }
    fill(0x482511, 0, 1.5, 0.3)
    fill(0x502e19, 0, 0)
    fill(0xfff4d6, 1, 0)
  }
}
