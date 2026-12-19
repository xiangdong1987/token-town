// 火箭发射台的发射与回收循环：只是画面表现，按时钟计算，不保存状态，服务器不参与。

/** 一个循环的时长（毫秒）。 */
export const ROCKET_CYCLE = 24000
/** 火箭飞到多高（世界像素）算飞出画面。 */
export const ROCKET_APOGEE = 220

const IGNITE = 15000
const LIFTOFF = 16500
const GONE = 19500
const RETURN = 20500
const LANDED = 23500

export type RocketPhase = 'idle' | 'ignite' | 'ascent' | 'away' | 'descent' | 'landed'

export interface RocketPose {
  phase: RocketPhase
  /** 离发射台的高度（像素，向上为正）。 */
  lift: number
  /** 左右抖动（像素）。 */
  shake: number
  /** 火箭不透明度。 */
  alpha: number
  /** 尾焰强度 0–1。 */
  flame: number
  /** 发射台上的烟 0–1。 */
  smoke: number
}

/** 每座发射台按格子错开发射时间，世界地图上不会同时起飞。 */
export function rocketOffset(x: number, y: number): number {
  return ((x * 31 + y * 17) * 977) % ROCKET_CYCLE
}

export function rocketPose(time: number, offset = 0): RocketPose {
  const t = (((time + offset) % ROCKET_CYCLE) + ROCKET_CYCLE) % ROCKET_CYCLE
  if (t < IGNITE) return { phase: 'idle', lift: 0, shake: 0, alpha: 1, flame: 0, smoke: 0 }
  if (t < LIFTOFF) {
    const p = (t - IGNITE) / (LIFTOFF - IGNITE)
    return { phase: 'ignite', lift: 0, shake: Math.floor(t / 60) % 2 ? 1 : -1, alpha: 1, flame: p, smoke: p }
  }
  if (t < GONE) {
    const p = (t - LIFTOFF) / (GONE - LIFTOFF)
    return { phase: 'ascent', lift: Math.round(ROCKET_APOGEE * p * p), shake: 0, alpha: p < 0.8 ? 1 : (1 - p) / 0.2, flame: 1, smoke: 1 - p }
  }
  if (t < RETURN) return { phase: 'away', lift: ROCKET_APOGEE, shake: 0, alpha: 0, flame: 0, smoke: 0 }
  if (t < LANDED) {
    const p = (t - RETURN) / (LANDED - RETURN)
    return { phase: 'descent', lift: Math.round(ROCKET_APOGEE * (1 - p) * (1 - p)), shake: 0, alpha: Math.min(1, p / 0.2), flame: 1, smoke: p > 0.8 ? (p - 0.8) / 0.2 : 0 }
  }
  const p = (t - LANDED) / (ROCKET_CYCLE - LANDED)
  return { phase: 'landed', lift: 0, shake: 0, alpha: 1, flame: 0, smoke: 1 - p }
}
