export const modes = ['auto', 'sun', 'cloud', 'rain', 'snow'] as const
export type Mode = typeof modes[number]
export type Weather = Exclude<Mode, 'auto'>

// 每五分钟一段，同一时刻所有来访者看到相同的天气。手动选择只影响本机。
export const period = 5 * 60_000
const cycle: Weather[] = ['sun', 'cloud', 'rain', 'cloud', 'sun', 'snow']

export function weatherAt(mode: Mode, now: number): Weather {
  return mode === 'auto' ? cycle[Math.floor(now / period) % cycle.length] : mode
}

export function preferences(raw: string | null) {
  const defaults = { mode: 'auto' as Mode, music: false, volume: 35 }
  try {
    const data = JSON.parse(raw ?? '{}')
    return {
      mode: modes.find(m => m === data.mode) ?? defaults.mode,
      music: data.music === true,
      volume: Number.isFinite(data.volume) ? Math.min(100, Math.max(0, data.volume)) : defaults.volume,
    }
  } catch {
    return defaults
  }
}

// 低分辨率像素层，独立于地图缩放和地块点击。
export function animateWeather(canvas: HTMLCanvasElement, sky: Weather) {
  const ctx = canvas.getContext('2d')
  if (!ctx || sky === 'sun') return
  const motion = matchMedia('(prefers-reduced-motion: reduce)')
  const particles = Array.from({ length: 320 }, () => ({
    x: Math.random(), y: Math.random(), speed: 0.6 + Math.random() * 0.6,
  }))
  let frame = 0
  let last = -Infinity
  function draw(ms: number) {
    if (!ctx) return
    if (!motion.matches) frame = requestAnimationFrame(draw)
    if (ms - last < 33) return
    last = ms
    const w = canvas.width, h = canvas.height, t = ms / 1000
    ctx.clearRect(0, 0, w, h)
    if (sky === 'cloud') {
      ctx.fillStyle = '#303d6818'
      for (const p of particles.slice(0, 6)) {
        const x = Math.floor((p.x * (w + 140) + t * 5 * p.speed) % (w + 140)) - 140
        const y = Math.floor(p.y * h)
        ctx.beginPath()
        ctx.rect(x, y, 120, 16)
        ctx.rect(x + 14, y - 10, 86, 33)
        ctx.rect(x + 39, y - 18, 38, 10)
        ctx.fill()
      }
      return
    }
    const rain = sky === 'rain'
    const count = Math.min(particles.length, Math.ceil(w * h / (rain ? 850 : 1500)))
    for (let i = 0; i < count; i++) {
      const p = particles[i]
      const drift = rain ? -42 * t * p.speed : Math.sin(t + i) * 6 + t * 3
      const x = Math.floor(((p.x * w + drift) % w + w) % w)
      const y = Math.floor((p.y * h + t * p.speed * (rain ? 185 : 21)) % h)
      ctx.fillStyle = rain ? '#ccedff99' : '#ffffffdd'
      if (rain) {
        ctx.fillRect(x, y, 1, 3)
        ctx.fillRect(x - 1, y + 3, 1, 3)
      } else {
        const size = p.speed > 1 ? 2 : 1
        ctx.fillRect(x, y, size, size)
      }
    }
  }
  function reset() {
    cancelAnimationFrame(frame)
    canvas.width = Math.max(1, Math.ceil(canvas.clientWidth / 3))
    canvas.height = Math.max(1, Math.ceil(canvas.clientHeight / 3))
    last = -Infinity
    draw(performance.now())
  }
  reset()
  const resize = new ResizeObserver(reset)
  resize.observe(canvas)
  motion.addEventListener('change', reset)
  return () => {
    cancelAnimationFrame(frame)
    resize.disconnect()
    motion.removeEventListener('change', reset)
    ctx.clearRect(0, 0, canvas.width, canvas.height)
  }
}
