// 把 scenery.ts 算出的点缀画进岛屿场景：静态的花草石头，加上蝴蝶、螃蟹和偶尔跃出水面的鱼。
// 图集加载失败就什么都不画；这里只管显示，没有任何规则。
import type Phaser from 'phaser'
import type { SceneView } from './IslandScene'
import { moorings } from './harbor'
import { TILE_H, tileToScreen } from './iso'
import {
  type SceneryItem,
  BUTTERFLY_FRAMES,
  CRAB_FRAMES,
  FISH_FRAME,
  FRAME,
  STANDING,
  butterflyHosts,
  crabWalk,
  fishJump,
  fishSpots,
  flutter,
  scatter,
} from './scenery'
import { blockedTiles } from './wonders'

const KEY = 'scenery'
/**
 * 贴在地上的点缀：只在地形之上，在船、居民的影子、一切建筑和居民之下。
 * 比 1 小是因为贴图没加载成功的建筑是用代码画在深度 1 的那一层上的，花草不能盖到它们身上。
 */
const FLAT_DEPTH = 0.5
/** 鱼和水花：在礁石之上。 */
const FISH_DEPTH = 0.7
/** 两次鱼跃之间隔多久（毫秒）。 */
const FISH_GAP = [4000, 9000] as const

/** 点缀立在地块上的位置：格子底边中点落在地块中心稍下。 */
function place(item: SceneryItem): { x: number; y: number } {
  const { sx, sy } = tileToScreen(item.x, item.y)
  return { x: Math.round(sx + item.dx), y: Math.round(sy + 3 + item.dy) }
}

export class SceneryLayer {
  private images: Phaser.GameObjects.Image[] = []
  private crabs: { image: Phaser.GameObjects.Image; x: number; phase: number }[] = []
  private butterflies: { image: Phaser.GameObjects.Image; x: number; y: number; phase: number; frames: readonly [number, number] }[] = []
  private fish?: { image: Phaser.GameObjects.Image; ring: Phaser.GameObjects.Graphics }
  private jump: { x: number; y: number; start: number; flip: boolean } | null = null
  private nextJump = 0
  private spots: { x: number; y: number }[] = []
  private boats: { sx: number; sy: number }[] = []
  private layout = ''
  private paused = false

  constructor(private scene: Phaser.Scene) {}

  static preload(scene: Phaser.Scene) {
    scene.load.spritesheet(KEY, '/assets/scenery/scenery.png', { frameWidth: 16, frameHeight: 16 })
  }

  sync(view: SceneView) {
    if (!this.scene.textures.exists(KEY)) return
    // 进入回放：会动的都停住；正跳在半空的鱼直接收起来，免得定在空中
    if (view.replaying && !this.paused) this.endJump()
    this.paused = view.replaying
    const built = [...view.buildings, ...view.draft]
    const blocked = blockedTiles(view.wonders ?? [])
    const occupied = [...built, ...blocked, ...(view.sceneryFree ?? [])]
    const seed = view.scenerySeed ?? view.islandId ?? 0
    // 只有地形、铺装或占地变了才重排；价格、库存、选中工具之类的刷新不动点缀。
    // 建筑种类也算进去：船停在哪取决于港口建筑是哪一种。
    const layout = JSON.stringify([seed, view.terrain, view.paving ?? null, built.map((b) => [b.kind, b.x, b.y]), blocked, view.sceneryFree ?? null])
    if (layout === this.layout) return
    this.layout = layout
    this.clear()
    this.boats = moorings(view.terrain, view.buildings)
    const items = scatter({ terrain: view.terrain, occupied, paving: view.paving, avoid: this.boats }, seed)
    this.spots = fishSpots(view.terrain, items.filter((i) => i.ground === 'sea'))
    for (const item of items) {
      const { x, y } = place(item)
      const standing = STANDING.has(item.name)
      const image = this.scene.add
        .image(x, y, KEY, FRAME[item.name])
        .setOrigin(0.5, 1)
        // 立着的按所在地块参与前后遮挡（偏上的略靠后）；贴地的不翻转光照方向也无所谓
        .setDepth(standing ? 10 + item.x + item.y + item.dy / TILE_H - 0.05 : FLAT_DEPTH)
        .setFlipX(!standing && item.flip)
      this.images.push(image)
      if (item.name === 'crab') this.crabs.push({ image, x, phase: item.x * 7 + item.y })
    }
    butterflyHosts(items, seed).forEach((host, i) => {
      const { x, y } = place(host)
      const frames = BUTTERFLY_FRAMES[i % BUTTERFLY_FRAMES.length]
      const image = this.scene.add
        .image(x, y, KEY, frames[0])
        .setOrigin(0.5, 1)
        .setDepth(10 + host.x + host.y + 1.5)
      this.images.push(image)
      this.butterflies.push({ image, x, y, phase: i * 2 + 1, frames })
    })
    // 回放里 update 不跑，这里先摆好一次姿势：蝴蝶停在花的上方，而不是压在花上
    this.pose(this.scene.time.now)
  }

  update(time: number) {
    if (this.paused) return
    this.pose(time)
    this.updateFish(time)
  }

  /** 螃蟹和蝴蝶此刻的位置。 */
  private pose(time: number) {
    for (const c of this.crabs) {
      const pose = crabWalk(time, c.phase)
      c.image.setX(c.x + pose.dx).setFrame(CRAB_FRAMES[pose.frame])
    }
    for (const b of this.butterflies) {
      const pose = flutter(time, b.phase)
      b.image.setPosition(b.x + pose.dx, b.y + pose.dy).setFrame(b.frames[pose.frame])
    }
  }

  /** 鱼跃：隔几秒在看得见的开阔水面上随机挑一处。时间和地点是真随机，不影响任何别的东西。 */
  private updateFish(time: number) {
    if (!this.jump) {
      if (time < this.nextJump) return
      this.nextJump = time + FISH_GAP[0] + Math.random() * (FISH_GAP[1] - FISH_GAP[0])
      const seen = this.scene.cameras.main.worldView
      const open = this.spots
        .map((s) => tileToScreen(s.x, s.y))
        .filter((p) => seen.contains(p.sx, p.sy) && this.boats.every((b) => Math.hypot(b.sx - p.sx, b.sy - p.sy) > 40))
      const spot = open[Math.floor(Math.random() * open.length)]
      if (!spot) return
      this.jump = { x: spot.sx, y: spot.sy, start: time, flip: Math.random() < 0.5 }
    }
    const pose = fishJump(time - this.jump.start)
    if (!this.fish) {
      this.fish = {
        image: this.scene.add.image(0, 0, KEY, FISH_FRAME).setOrigin(0.5, 14.5 / 16).setDepth(FISH_DEPTH),
        ring: this.scene.add.graphics().setDepth(FISH_DEPTH - 0.05),
      }
    }
    const { image, ring } = this.fish
    ring.clear()
    if (!pose) {
      image.setVisible(false)
      this.jump = null
      return
    }
    // 贴图里鱼头朝左：不翻转就往左游，翻转了往右游。抬头时朝左的鱼要顺时针转，朝右的逆时针。
    const dir = this.jump.flip ? 1 : -1
    image
      .setVisible(pose.fish)
      .setPosition(this.jump.x + dir * pose.forward, this.jump.y - pose.lift)
      .setFlipX(this.jump.flip)
      .setAngle(-dir * pose.pitch)
    if (pose.ripple > 0) {
      // 落水处一圈散开的水花
      const r = Math.round(pose.ripple)
      const cx = Math.round(this.jump.x + dir * pose.forward)
      const cy = Math.round(this.jump.y)
      ring.fillStyle(0xd6f0fb, pose.alpha)
      ring.fillRect(cx - r, cy - 1, 2, 1).fillRect(cx + r - 1, cy - 1, 2, 1)
      ring.fillRect(cx - r + 2, cy - Math.max(2, r >> 1), r, 1).fillRect(cx - r + 2, cy + Math.max(1, r >> 1) - 1, r, 1)
    }
  }

  private clear() {
    for (const image of this.images) image.destroy()
    this.images = []
    this.crabs = []
    this.butterflies = []
    this.endJump()
  }

  private endJump() {
    this.jump = null
    this.fish?.image.setVisible(false)
    this.fish?.ring.clear()
  }
}
