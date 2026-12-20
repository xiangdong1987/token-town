import score from './score.json'

// Claude 创作的 16 小节循环。用音频时钟提前排音，页面隐藏时暂停时钟。
const eighth = 30 / 88

export function createMusic(volume: number) {
  const audio = new AudioContext()
  const master = audio.createGain()
  master.connect(audio.destination)
  master.gain.value = volume / 100
  let next = audio.currentTime + 0.06
  let step = 0
  let timer: number | undefined

  function note(midi: number, at: number, length: number, level: number, wave: OscillatorType) {
    if (!midi) return
    const osc = audio.createOscillator()
    const envelope = audio.createGain()
    osc.type = wave
    osc.frequency.value = 440 * 2 ** ((midi - 69) / 12)
    envelope.gain.setValueAtTime(0, at)
    envelope.gain.linearRampToValueAtTime(level, at + 0.018)
    envelope.gain.exponentialRampToValueAtTime(0.0001, at + length)
    osc.connect(envelope).connect(master)
    osc.start(at)
    osc.stop(at + length)
  }

  function schedule() {
    next = Math.max(next, audio.currentTime)
    while (next < audio.currentTime + 0.5) {
      const bar = score[Math.floor(step / 8)]
      const beat = step % 8
      const [bass, ...chord] = bar.chord
      if (beat % 4 === 0) note(bass, next, 1.65, 0.21, 'sine')
      if (beat % 2 === 1) note(chord[[0, 1, 2, 1][(beat - 1) / 2]], next, 1.1, 0.08, 'sine')
      note(bar.notes[beat], next, 1.35, 0.13, 'triangle')
      note(bar.notes[beat], next + eighth * 1.5, 0.82, 0.032, 'sine')
      step = (step + 1) % (score.length * 8)
      next += eighth
    }
  }

  function stopTimer() {
    window.clearInterval(timer)
    timer = undefined
  }

  return {
    play() {
      if (timer === undefined) {
        schedule()
        timer = window.setInterval(schedule, 150)
      }
      return audio.resume()
    },
    pause() {
      stopTimer()
      return audio.suspend()
    },
    volume(value: number) {
      master.gain.setTargetAtTime(value / 100, audio.currentTime, 0.025)
    },
    close() {
      stopTimer()
      void audio.close()
    },
  }
}
