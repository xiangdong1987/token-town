// 按画面上看得见的像素判断点中了谁。纯函数，不依赖 Phaser。

/** 一张贴图在世界坐标里的位置；Phaser 的 Image 直接满足。 */
export interface Pickable {
  x: number
  y: number
  width: number
  height: number
  originX: number
  originY: number
  depth: number
}

/** 这一点上最靠前、且像素不透明的那张；深度相同取后画的。opaque 收到的是贴图内的整数像素。 */
export function topmostAt<T extends Pickable>(
  items: T[], wx: number, wy: number, opaque: (item: T, px: number, py: number) => boolean,
): T | null {
  let best: T | null = null
  for (const item of items) {
    if (best && item.depth < best.depth) continue
    const px = Math.floor(wx - item.x + item.originX * item.width)
    const py = Math.floor(wy - item.y + item.originY * item.height)
    if (px < 0 || py < 0 || px >= item.width || py >= item.height) continue
    if (opaque(item, px, py)) best = item
  }
  return best
}
