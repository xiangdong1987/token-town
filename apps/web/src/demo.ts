import { createApp } from 'vue'
import IslandAtmosphere from './components/IslandAtmosphere.vue'
import Phaser from 'phaser'
import { IslandScene } from './IslandScene'
import type { Building, Kind } from './api'
import { tileToScreen } from './iso'
import { t } from './i18n'
import type { Weather } from './weather'

const at = (kind: Kind, x: number, y: number): Building => ({ kind, x, y, name: null })
const buildings = [
  at('fishstall', 22, 11), at('boathouse', 20, 10), at('lighthouse', 22, 8),
  at('fishcrate', 23, 12), at('lifebuoy', 24, 10),
  at('desk', 16, 14), at('studio', 15, 11), at('fountain', 15, 15),
  at('fruitstall', 12, 16), at('mailbox', 13, 16), at('maple', 17, 11),
  at('signpost', 17, 19), at('mushrooms', 14, 20), at('maple', 13, 20),
  at('shop', 14, 17), at('bench', 17, 17), at('planter', 18, 14),
  at('home', 12, 14), at('windmill', 12, 12), at('clocktower', 14, 12),
  at('greenhouse', 20, 17), at('lamp', 16, 19), at('tree', 11, 18),
  at('gazebo', 16, 21), at('well', 18, 19), at('barn', 20, 14),
  at('tree', 11, 15), at('tree', 19, 12), at('tree', 21, 16), at('tree', 22, 14),
  at('lamp', 19, 16), at('planter', 13, 19), at('launchpad', 18, 16),
]
const terrain = Array.from({ length: 32 }, (_, y) => Array.from({ length: 32 }, (_, x) => {
  const u = x - y, v = x + y - 32
  if ((u - 11) ** 2 / 32 + v * v / 30 <= 1) return '.'
  if (u * u / 144 + v * v / 115 > 1 + Math.cos(x * 2 + y) * 0.09) return '~'
  return v >= 7 && u < 2 && !buildings.some(b => b.x === x && b.y === y) ? '=' : '.'
}).join(''))

let focus = 'all'
let islandId = 0
class DemoScene extends IslandScene {
  create() {
    super.create()
    // 仅演示岛的小径，在草地上铺两条相交的石板路。
    const path = this.add.graphics().setDepth(0.5)
    for (let i = 12; i <= 20; i++) {
      for (const [x, y] of [[i, 15], [15, i]]) {
        if (terrain[y][x] !== '.' || buildings.some(b => b.x === x && b.y === y)) continue
        const { sx, sy } = tileToScreen(x, y)
        for (let j = -1; j <= 1; j++) {
          const px = sx + j * 5 - 3
          const py = sy + (x === 15 ? -1 : 1) * j * 3 - 1
          path.fillStyle(0xa48d55).fillRect(px, py + 1, 7, 3)
          path.fillStyle((i + j) % 2 ? 0xead298 : 0xe2be7e).fillRect(px, py, 7, 3)
        }
      }
    }
    center()
    this.scale.on('resize', center)
  }
}
/** 上面那两条小径经过的地块：不在 paving 里，要单独告诉场景别往上放点缀。 */
const pathTiles: { x: number; y: number }[] = []
for (let i = 12; i <= 20; i++) pathTiles.push({ x: i, y: 15 }, { x: 15, y: i })
const scene = new DemoScene(() => {})
const pause = document.querySelector<HTMLButtonElement>('#pause')!
function center() {
  const b = buildings.find(b => b.kind === focus)
  const { sx, sy } = b ? tileToScreen(b.x, b.y) : tileToScreen(17, 15)
  const zoom = Math.min(innerWidth / 530, innerHeight / 255)
  // 发射台：镜头拉远一点、上移，留出火箭升空的高度。
  if (focus === 'launchpad' && b) return void scene.cameras.main.setZoom(Math.max(2, Math.min(3, Math.floor(innerHeight / 250)))).centerOn(sx, sy - 70)
  scene.cameras.main.setZoom(focus === 'fishstall' ? Math.max(2, Math.min(5, Math.floor(innerWidth / 234))) : b ? Math.max(4, Math.min(7, Math.floor(innerWidth / 135))) : Math.max(1.5, Math.round(zoom)))
    .centerOn(sx, sy - 8)
}
function play() {
  scene.setView({ terrain, buildings, draft: [], islandId: ++islandId, tool: null, errorTile: null,
    replaying: false, inStock: true, scenerySeed: 7, sceneryFree: pathTiles })
}
play()
new Phaser.Game({
  parent: 'town', type: Phaser.AUTO, pixelArt: true, roundPixels: true, banner: false,
  scale: { mode: Phaser.Scale.RESIZE, width: '100%', height: '100%' }, scene,
})
function restart() {
  scene.scene.resume()
  pause.textContent = t('scene.pause')
  play()
  center()
}
document.querySelectorAll<HTMLButtonElement>('[data-focus]').forEach(button => {
  button.onclick = () => {
    focus = button.dataset.focus!
    document.querySelectorAll('[data-focus]').forEach(b => b.setAttribute('aria-pressed', String(b === button)))
    restart()
  }
})
pause.onclick = () => {
  const paused = scene.scene.isPaused()
  if (paused) scene.scene.resume()
  else scene.scene.pause()
  pause.textContent = t(paused ? 'scene.pause' : 'scene.resume')
}
document.querySelector<HTMLButtonElement>('#reset')!.onclick = restart

createApp(IslandAtmosphere, { onSky: (sky: Weather) => scene.setWeather(sky) }).mount('#atmosphere')

