// 把奇观画进岛屿场景：运行时加载每件的图集，一格一块。
// 岛页每秒刷新一次，所以单独一层，只在内容变了或图集到了时重建；这里只管显示，没有任何规则。
import type Phaser from 'phaser'
import type { SceneView } from './IslandScene'
import { TILE_H, TILE_W } from './iso'
import { tileTop } from './terrainArt'
import {
  type SceneWonder,
  pieceOriginY,
  pieceSprites,
  texturesToDrop,
  usesPlaceholder,
  wonderLayoutKey,
} from './wonders'

/** 占位块的贴图键。不能以 'wonder-' 开头，否则会被当成用不着的图集释放掉。 */
const BLOCK_KEY = 'block-wonder'
const BLOCK_HEIGHT = 32

/** 同一个键下图集地址或块高变了，就得重新加载。 */
const sourceOf = (w: SceneWonder) => `${w.pieceHeight} ${w.atlas}`

export class WonderLayer {
  private images: Phaser.GameObjects.Image[] = []
  /** 已建成的奇观的每一块贴图和它所在的格子；预览不在里面，点不中。 */
  private built = new Map<Phaser.GameObjects.Image, { x: number; y: number }>()
  private wonders: SceneWonder[] = []
  /** 下面三个都以贴图键为键：已建好的贴图来源、还在路上的图片、加载失败的来源。 */
  private loaded = new Map<string, string>()
  private pending = new Map<string, { source: string; image: HTMLImageElement }>()
  private failed = new Map<string, string>()
  private layout = ''

  constructor(private scene: Phaser.Scene) {}

  sync(view: SceneView) {
    const wonders = view.wonders ?? []
    const layout = wonderLayoutKey(view.islandId, wonders)
    if (layout === this.layout) return
    this.layout = layout
    this.wonders = wonders
    this.rebuild()
  }

  /** 已建成的奇观贴图，供点击判断。 */
  pickable(): Phaser.GameObjects.Image[] {
    return [...this.built.keys()]
  }

  /** 这张贴图是哪一格的奇观；不是奇观返回 undefined。 */
  tileOf(image: Phaser.GameObjects.Image): { x: number; y: number } | undefined {
    return this.built.get(image)
  }

  private rebuild() {
    for (const image of this.images) image.destroy()
    this.images = []
    this.built.clear()
    // 被下架、已拆除的不留图
    const wanted = new Map(this.wonders.filter((w) => w.state === 'live' && w.atlas).map((w) => [w.key, w]))
    const stale = (key: string, source: string) => {
      const w = wanted.get(key)
      return !w || sourceOf(w) !== source
    }
    const keep = [...this.loaded].filter(([key, source]) => !stale(key, source)).map(([key]) => key)
    for (const key of texturesToDrop(this.scene.textures.getTextureKeys(), keep)) {
      this.scene.textures.remove(key)
      this.loaded.delete(key)
    }
    // 不再要的：半路上的图到了也不理；失败记录忘掉，下次回到这座岛再试
    for (const [key, p] of this.pending) if (stale(key, p.source)) this.pending.delete(key)
    for (const [key, source] of this.failed) if (stale(key, source)) this.failed.delete(key)
    for (const [key, w] of wanted) {
      if (!this.loaded.has(key) && !this.pending.has(key) && !this.failed.has(key)) this.load(w)
    }
    this.draw()
  }

  /** 图集自己用 Image 加载（网址和 data: 地址一样处理）：失败只影响这一件，也不牵扯场景的加载队列。 */
  private load(w: SceneWonder) {
    const { key, pieceHeight } = w
    const source = sourceOf(w)
    const image = new Image()
    this.pending.set(key, { source, image })
    // 回调回来时这次加载可能已经作废（换岛了），或场景已经销毁
    const current = () => this.scene.sys.isActive() && this.pending.get(key)?.image === image
    image.onload = () => {
      if (!current()) return
      this.pending.delete(key)
      this.scene.textures.addSpriteSheet(key, image, { frameWidth: TILE_W, frameHeight: pieceHeight })
      this.loaded.set(key, source)
      this.rebuild()
    }
    image.onerror = () => {
      if (!current()) return
      this.pending.delete(key)
      this.failed.set(key, source)
      console.warn('素材加载失败：', key)
    }
    image.src = w.atlas
  }

  private draw() {
    const ready = new Set(this.loaded.keys())
    for (const w of this.wonders) {
      const block = usesPlaceholder(w, ready)
      if (block) this.ensureBlock()
      const originY = pieceOriginY(block ? BLOCK_HEIGHT : w.pieceHeight)
      for (const piece of pieceSprites(w)) {
        // 和建筑一样：原点对准地块中心，坐标取整以配合 roundPixels
        const { cx, top } = tileTop(piece.x, piece.y)
        const image = this.scene.add
          .image(Math.round(cx), Math.round(top + TILE_H / 2), block ? BLOCK_KEY : w.key, block ? undefined : piece.frame)
          .setOrigin(0.5, originY)
          .setDepth(piece.depth)
          .setAlpha(w.ghost ? 0.5 : 1)
        this.images.push(image)
        if (!w.ghost) this.built.set(image, { x: piece.x, y: piece.y })
      }
    }
  }

  /** 代码画的中性灰色小方块，整个场景只画一次。底面中心在 (16, BLOCK_HEIGHT - 8)。 */
  private ensureBlock() {
    if (this.scene.textures.exists(BLOCK_KEY)) return
    const g = this.scene.make.graphics({}, false)
    // 逐列画：顶面是菱形，下面接左右两个侧面
    for (let i = 0; i < 12; i++) {
      const half = Math.floor(i / 2) + 1
      for (const [x, side] of [[4 + i, 0x7d7d7d], [27 - i, 0x5f5f5f]]) {
        g.fillStyle(0xa6a6a6).fillRect(x, 14 - half, 1, half * 2)
        g.fillStyle(side).fillRect(x, 14 + half, 1, 10)
      }
    }
    g.generateTexture(BLOCK_KEY, TILE_W, BLOCK_HEIGHT)
    g.destroy()
  }
}
