// 岛屿地图。只负责绘制与把点击交给界面，不做任何规则判断。
// 所有图形都用代码绘制，是原创占位图。
import Phaser from 'phaser'
import type { Building, Kind } from './api'
import { MAP_SIZE, ORIGIN_X, ORIGIN_Y, TILE_H, TILE_W, diamond, screenToTile, tileToScreen } from './iso'

export const CANVAS_W = MAP_SIZE * TILE_W
export const CANVAS_H = MAP_SIZE * TILE_H + ORIGIN_Y + 40

export interface SceneView {
  terrain: string[]
  buildings: Building[]
  /** 计划中、尚未确认的建筑，半透明显示 */
  draft: Building[]
  /** 当前选中的建造工具；访客或未选工具时为 null */
  tool: Kind | null
  /** 预览出错的地块 */
  errorTile: { x: number; y: number } | null
}

const COLORS = {
  sea: 0x3a6d8c,
  seaDeep: 0x2f5a75,
  river: 0x5aa6c6,
  riverLight: 0x9fd3e6,
  grass: 0x7db35b,
  grassAlt: 0x74aa53,
  edge: 0x5f8f45,
}

export class IslandScene extends Phaser.Scene {
  private view: SceneView = { terrain: [], buildings: [], draft: [], tool: null, errorTile: null }
  private ground!: Phaser.GameObjects.Graphics
  private water!: Phaser.GameObjects.Graphics
  private objects!: Phaser.GameObjects.Graphics
  private hoverLayer!: Phaser.GameObjects.Graphics
  private labels: Phaser.GameObjects.Text[] = []
  private hover: { x: number; y: number } | null = null
  private ready = false

  constructor(private readonly onTile: (x: number, y: number) => void) {
    super('island')
  }

  create() {
    this.ground = this.add.graphics()
    this.water = this.add.graphics()
    this.objects = this.add.graphics()
    this.hoverLayer = this.add.graphics()
    // 岛屿只占地图中间，放大镜头让建筑看得清
    this.cameras.main.setZoom(1.4).centerOn(ORIGIN_X, ORIGIN_Y + (MAP_SIZE * TILE_H) / 2)
    this.input.on('pointermove', (p: Phaser.Input.Pointer) => {
      this.hover = screenToTile(p.worldX, p.worldY)
      this.drawHover()
    })
    this.input.on('pointerout', () => {
      this.hover = null
      this.drawHover()
    })
    this.input.on('pointerdown', (p: Phaser.Input.Pointer) => {
      const t = screenToTile(p.worldX, p.worldY)
      if (t) this.onTile(t.x, t.y)
    })
    this.ready = true
    this.redraw()
  }

  setView(view: SceneView) {
    this.view = view
    if (this.ready) this.redraw()
  }

  update(time: number) {
    this.drawWater(time)
  }

  private tile(x: number, y: number): string {
    return this.view.terrain[y]?.[x] ?? '~'
  }

  private occupied(x: number, y: number): boolean {
    return [...this.view.buildings, ...this.view.draft].some((b) => b.x === x && b.y === y)
  }

  private redraw() {
    this.drawGround()
    this.drawObjects()
    this.drawHover()
  }

  private drawGround() {
    const g = this.ground
    g.clear()
    for (let y = 0; y < MAP_SIZE; y++) {
      for (let x = 0; x < MAP_SIZE; x++) {
        const t = this.tile(x, y)
        if (t === '.') {
          g.fillStyle((x + y) % 2 ? COLORS.grass : COLORS.grassAlt)
        } else {
          g.fillStyle((x * 7 + y * 3) % 5 ? COLORS.sea : COLORS.seaDeep)
        }
        g.fillPoints(diamond(x, y), true)
        if (t === '.' && this.tile(x, y + 1) !== '.') {
          // 草地边缘的土坡
          const [, r, b] = diamond(x, y)
          g.fillStyle(COLORS.edge)
          g.fillRect(b.x - 1, b.y, r.x - b.x + 1, 3)
        }
      }
    }
  }

  /** 河水：底色 + 缓慢移动的亮纹。 */
  private drawWater(time: number) {
    const g = this.water
    g.clear()
    const phase = Math.floor(time / 450)
    for (let y = 0; y < MAP_SIZE; y++) {
      for (let x = 0; x < MAP_SIZE; x++) {
        if (this.tile(x, y) !== '=') continue
        g.fillStyle(COLORS.river)
        g.fillPoints(diamond(x, y), true)
        if ((y + phase) % 4 === 0) {
          const { sx, sy } = tileToScreen(x, y)
          g.fillStyle(COLORS.riverLight, 0.8)
          g.fillRect(sx - 6, sy - 1, 12, 2)
        }
      }
    }
  }

  private drawObjects() {
    const g = this.objects
    g.clear()
    this.labels.forEach((l) => l.destroy())
    this.labels = []
    const all = [
      ...this.view.buildings.map((b) => ({ b, alpha: 1 })),
      ...this.view.draft.map((b) => ({ b, alpha: 0.5 })),
    ].sort((p, q) => p.b.x + p.b.y - (q.b.x + q.b.y))
    for (const { b, alpha } of all) {
      const { sx, sy } = tileToScreen(b.x, b.y)
      if (b.kind === 'tree') drawTree(g, sx, sy, alpha)
      if (b.kind === 'home') drawHome(g, sx, sy, alpha)
      if (b.kind === 'shop') drawShop(g, sx, sy, alpha)
      if (b.name) {
        const label = this.add
          .text(sx, sy - 40, b.name, { fontSize: '11px', color: '#fff8e8', backgroundColor: '#5a3b2ecc', padding: { x: 4, y: 2 } })
          .setOrigin(0.5, 1)
          .setAlpha(alpha)
        this.labels.push(label)
      }
    }
    if (this.view.errorTile) {
      const { x, y } = this.view.errorTile
      strokeCross(g, x, y, 0xd0342c)
    }
  }

  /** 可建：实线白框；不可建：虚线框加叉。形状不同，不只靠颜色区分。 */
  private drawHover() {
    const g = this.hoverLayer
    if (!g) return
    g.clear()
    const h = this.hover
    if (!h || !this.view.tool) return
    const ok = this.tile(h.x, h.y) === '.' && !this.occupied(h.x, h.y)
    if (ok) {
      g.lineStyle(2, 0xffffff, 1)
      g.strokePoints(diamond(h.x, h.y), true, true)
    } else {
      const pts = diamond(h.x, h.y)
      g.lineStyle(2, 0x2b2b2b, 0.9)
      for (let i = 0; i < 4; i++) {
        const a = pts[i]
        const b = pts[(i + 1) % 4]
        for (let s = 0; s < 1; s += 0.25) {
          g.lineBetween(a.x + (b.x - a.x) * s, a.y + (b.y - a.y) * s, a.x + (b.x - a.x) * (s + 0.12), a.y + (b.y - a.y) * (s + 0.12))
        }
      }
      strokeCross(g, h.x, h.y, 0x2b2b2b)
    }
  }
}

function strokeCross(g: Phaser.GameObjects.Graphics, x: number, y: number, color: number) {
  const { sx, sy } = tileToScreen(x, y)
  g.lineStyle(2, color, 1)
  g.lineBetween(sx - 5, sy - 3, sx + 5, sy + 3)
  g.lineBetween(sx - 5, sy + 3, sx + 5, sy - 3)
}

function drawTree(g: Phaser.GameObjects.Graphics, sx: number, sy: number, alpha: number) {
  g.fillStyle(0x6b4a2b, alpha)
  g.fillRect(sx - 2, sy - 10, 4, 10)
  g.fillStyle(0x3f7d3a, alpha)
  g.fillCircle(sx, sy - 16, 9)
  g.fillStyle(0x58a04b, alpha)
  g.fillCircle(sx - 3, sy - 20, 6)
}

/** 等距方块：左右两面加顶面。 */
function drawBox(g: Phaser.GameObjects.Graphics, sx: number, sy: number, h: number, left: number, right: number, alpha: number) {
  const w = TILE_W / 2 - 2
  const d = TILE_H / 2 - 1
  g.fillStyle(left, alpha)
  g.fillPoints([{ x: sx - w, y: sy - h }, { x: sx, y: sy + d - h }, { x: sx, y: sy + d }, { x: sx - w, y: sy }], true)
  g.fillStyle(right, alpha)
  g.fillPoints([{ x: sx, y: sy + d - h }, { x: sx + w, y: sy - h }, { x: sx + w, y: sy }, { x: sx, y: sy + d }], true)
}

function drawHome(g: Phaser.GameObjects.Graphics, sx: number, sy: number, alpha: number) {
  drawBox(g, sx, sy, 14, 0xd29a68, 0xb27a4c, alpha)
  // 屋顶
  g.fillStyle(0xb5483a, alpha)
  g.fillTriangle(sx - 15, sy - 14, sx, sy - 30, sx + 15, sy - 14)
  g.fillStyle(0x8f3429, alpha)
  g.fillTriangle(sx, sy - 30, sx + 15, sy - 14, sx, sy - 7)
  // 暖色窗光
  g.fillStyle(0xffd27a, alpha)
  g.fillRect(sx - 9, sy - 8, 4, 4)
}

function drawShop(g: Phaser.GameObjects.Graphics, sx: number, sy: number, alpha: number) {
  drawBox(g, sx, sy, 16, 0x7fb7ad, 0x5f978d, alpha)
  // 条纹遮阳篷
  for (let i = 0; i < 4; i++) {
    g.fillStyle(i % 2 ? 0xf3ead8 : 0xd9534f, alpha)
    g.fillTriangle(sx - 15 + i * 4, sy - 16 + i * 2, sx - 11 + i * 4, sy - 18 + i * 2, sx - 11 + i * 4, sy - 12 + i * 2)
  }
  g.fillStyle(0x4b3a2f, alpha)
  g.fillRect(sx - 15, sy - 22, 30, 5)
  // 亮灯的橱窗
  g.fillStyle(0xffd27a, alpha)
  g.fillRect(sx + 4, sy - 9, 8, 6)
}
