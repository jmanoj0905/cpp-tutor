/** What makes the sounds. All of them are worked out here; nothing is
 * downloaded. The film's track and the live page use the same ones. */

import { TAU, clamp, hash, lerp } from '../gl/math'
import type { Heard } from './ear'

/** A tile set down on others: a few hard, short tones and a small thud. */
export function clack(rate: number, seed: number): Float32Array<ArrayBuffer> {
  const out = new Float32Array(Math.round(rate * 0.15))
  const vary = (n: number, by: number) => 1 + (hash(seed, n) - 0.5) * by
  const base = 1500 * vary(1, 0.3)
  // Pitch, loudness and length of each tone.
  const tones = [
    [base, 0.5, 0.011],
    [base * 1.71 * vary(2, 0.08), 0.34, 0.008],
    [base * 2.63 * vary(3, 0.08), 0.2, 0.0055],
    [base * 3.9 * vary(4, 0.1), 0.09, 0.0035],
    [330 * vary(5, 0.25), 0.55, 0.014],
  ] as const
  let most = 0
  for (let i = 0; i < out.length; i++) {
    const t = i / rate
    let v = (hash(i, seed, 9) - 0.5) * 0.7 * Math.exp(-t / 0.0014)
    for (const [hz, loud, long] of tones) v += loud * Math.sin(TAU * hz * t) * Math.exp(-t / long)
    // It starts within half a millisecond, and is gone at the end.
    out[i] = v * Math.min(1, t / 0.0005) * Math.min(1, (0.15 - t) / 0.02)
    most = Math.max(most, Math.abs(out[i]!))
  }
  for (let i = 0; i < out.length; i++) out[i]! *= 0.95 / most
  return out
}

/** The answer of a large, soft room, left and right. */
export function room(rate: number, seconds: number): [Float32Array<ArrayBuffer>, Float32Array<ArrayBuffer>] {
  const side = (salt: number) => {
    const out = new Float32Array(Math.round(rate * seconds))
    let soft = 0
    for (let i = 0; i < out.length; i++) {
      const t = i / out.length
      // High tones go first.
      soft += (hash(i, salt, 3) * 2 - 1 - soft) * lerp(0.42, 0.05, Math.sqrt(t))
      out[i] = soft * Math.exp(-6.2 * t) * Math.min(1, (t * seconds) / 0.018) * (1 - t)
    }
    return out
  }
  return [side(1), side(2)]
}

/** Moving air, to be played round and round. */
export function hush(rate: number, seconds: number): Float32Array<ArrayBuffer> {
  const n = Math.round(rate * seconds)
  const over = Math.round(n * 0.2)
  const raw = new Float32Array(n + over)
  let [a, b] = [0, 0]
  for (let i = 0; i < raw.length; i++) {
    const w = hash(i, 5, 4) * 2 - 1
    a += (w - a) * 0.02
    b += (w - b) * 0.25
    raw[i] = a * 3 + b * 0.5
  }
  const out = raw.slice(0, n)
  // What comes after the end fades into the beginning.
  for (let i = 0; i < over; i++) out[i] = raw[i]! * Math.sqrt(i / over) + raw[n + i]! * Math.sqrt(1 - i / over)
  const most = out.reduce((m, x) => Math.max(m, Math.abs(x)), 0)
  return out.map((x) => (x / most) * 0.95)
}

// D, E, F sharp, A, B: no two of them clash.
const STEPS = [0, 2, 4, 7, 9]
/** The note of a step on that scale, from the D above middle C. */
export const pitch = (degree: number): number => 293.66 * 2 ** (Math.floor(degree / 5) + STEPS[((degree % 5) + 5) % 5]! / 12)
/** What a tile shows, as a note. */
export function degreeOf(text: string): number {
  const n = /^\d+$/.test(text) ? Number(text) : NaN
  if (Number.isNaN(n)) return text.length % 3
  return n < 10 ? 3 + n : ({ 10: 5, 20: 7, 30: 8, 90: 10 } as Record<number, number>)[n] ?? 5
}

/** The times of day: tones and how loud. */
export const CHORDS = {
  pink: [[73.42, 0.2], [146.83, 0.24], [220, 0.2], [329.63, 0.12], [369.99, 0.1], [554.37, 0.035]],
  dark: [[55, 0.2], [73.42, 0.22], [110, 0.22], [146.83, 0.14], [174.61, 0.07]],
  white: [[110, 0.22], [220, 0.22], [329.63, 0.14], [493.88, 0.07], [739.99, 0.025]],
} as const satisfies Record<string, readonly (readonly [number, number])[]>
export type Tone = keyof typeof CHORDS

/** How much wind there is when the camera covers its own distance from what it
 * looks at `speed` times a second. */
export const windAt = (speed: number): number => 1 - Math.exp(-speed / 3)

export class Voices {
  /** Everything passes through here. */
  readonly out: GainNode
  private readonly wet: GainNode
  private readonly tiles: AudioBuffer[]
  private readonly air: { gain: GainNode; band: BiquadFilterNode }
  private readonly chords = new Map<Tone, GainNode>()
  private grain = 0

  constructor(readonly ctx: BaseAudioContext) {
    this.out = this.gain(1)
    const limit = ctx.createDynamicsCompressor()
    limit.threshold.value = -9
    limit.knee.value = 6
    limit.ratio.value = 14
    limit.attack.value = 0.002
    limit.release.value = 0.18
    this.out.connect(limit).connect(ctx.destination)

    const answer = ctx.createConvolver()
    const sides = room(ctx.sampleRate, 2.6)
    answer.buffer = this.buffer(...sides)
    this.wet = this.gain(1)
    this.wet.connect(answer).connect(this.out)

    this.tiles = Array.from({ length: 10 }, (_, i) => this.buffer(clack(ctx.sampleRate, i)))

    const wind = ctx.createBufferSource()
    wind.buffer = this.buffer(hush(ctx.sampleRate, 4))
    wind.loop = true
    const band = ctx.createBiquadFilter()
    band.type = 'bandpass'
    band.Q.value = 0.55
    band.frequency.value = 300
    const gain = this.gain(0)
    wind.connect(band).connect(gain).connect(this.out)
    wind.start()
    this.air = { gain, band }
  }

  private gain(value: number): GainNode {
    const g = this.ctx.createGain()
    g.gain.value = value
    return g
  }
  private buffer(...sides: Float32Array<ArrayBuffer>[]): AudioBuffer {
    const b = this.ctx.createBuffer(sides.length, sides[0]!.length, this.ctx.sampleRate)
    sides.forEach((s, i) => b.copyToChannel(s, i))
    return b
  }
  /** A way out for one sound: how loud, where, and how much the room answers. */
  private place(loud: number, pan: number, wet: number): GainNode {
    const g = this.gain(loud)
    const p = this.ctx.createStereoPanner()
    p.pan.value = clamp(pan, -1, 1) * 0.75
    g.connect(p)
    p.connect(this.out)
    const w = this.gain(wet)
    p.connect(w).connect(this.wet)
    return g
  }

  /** One tile. `size` in field tiles: a large one is lower and louder. */
  tile(at: number, loud: number, pan = 0, size = 1, wet = 0.22, dull = 0): void {
    const s = this.ctx.createBufferSource()
    const n = this.grain++
    s.buffer = this.tiles[n % this.tiles.length]!
    s.playbackRate.value = (0.94 + 0.12 * hash(n, 77)) / Math.min(2.2, Math.max(1, size) ** 0.28)
    let to: AudioNode = this.place(loud, pan, wet)
    if (dull > 0) {
      const low = this.ctx.createBiquadFilter()
      low.type = 'lowpass'
      low.frequency.value = lerp(9000, 900, dull)
      low.connect(to)
      to = low
    }
    s.connect(to)
    s.start(Math.max(0, at))
  }

  /** A soft struck note, like a felt hammer on a bar. */
  note(at: number, hz: number, loud: number, pan = 0, long = 1.3): void {
    const out = this.place(loud, pan, 0.5)
    for (const [times, share, part] of [[1, 1, 1], [2.001, 0.16, 0.55], [3.98, 0.1, 0.13]] as const) {
      const o = this.ctx.createOscillator()
      o.frequency.value = hz * times
      const g = this.gain(0)
      g.gain.setValueAtTime(0, at)
      g.gain.linearRampToValueAtTime(share, at + 0.006)
      g.gain.setTargetAtTime(0, at + 0.006, (long * part) / 4)
      o.connect(g).connect(out)
      o.start(at)
      o.stop(at + long * part * 1.8 + 0.05)
    }
  }

  /** One tone along a line of moments. */
  glide(line: readonly { t: number; hz: number; loud: number; pan: number }[], loud: number): void {
    const [first, last] = [line[0], line.at(-1)]
    if (!first || !last) return
    const out = this.place(loud, 0, 0.8)
    for (const [times, share] of [[1, 1], [1.004, 0.7], [2, 0.12]] as const) {
      const o = this.ctx.createOscillator()
      const g = this.gain(0)
      const p = this.ctx.createStereoPanner()
      o.connect(g).connect(p).connect(out)
      o.start(first.t)
      o.stop(last.t + 0.4)
      for (const k of line) {
        o.frequency.linearRampToValueAtTime(k.hz * times, k.t)
        g.gain.linearRampToValueAtTime(k.loud * share, k.t)
        p.pan.linearRampToValueAtTime(clamp(k.pan, -1, 1) * 0.7, k.t)
      }
      g.gain.linearRampToValueAtTime(0, last.t + 0.3)
    }
  }

  /** Something heavy and soft: felt more than heard. */
  thud(at: number, loud: number, from = 120, to = 44, long = 0.3): void {
    const o = this.ctx.createOscillator()
    o.frequency.setValueAtTime(from, at)
    o.frequency.exponentialRampToValueAtTime(to, at + long * 0.5)
    const g = this.gain(0)
    g.gain.setValueAtTime(0, at)
    g.gain.linearRampToValueAtTime(1, at + 0.008)
    g.gain.setTargetAtTime(0, at + 0.012, long / 3)
    o.connect(g).connect(this.place(loud, 0, 0.12))
    o.start(at)
    o.stop(at + long * 2.5)
  }

  /** Something that was heard. `over`: seconds until the next picture. */
  play(h: Heard, at: number, over: number): void {
    switch (h.kind) {
      case 'tile':
        this.tile(at, 0.15 * Math.min(1.8, h.size ** 0.35), h.pan, h.size)
        break
      case 'says':
        // Values are the melody, names are not.
        this.note(at, pitch(degreeOf(h.text)), /^\d+$/.test(h.text) ? 0.14 : 0.055, h.pan)
        this.tile(at, 0.07, h.pan)
        break
      case 'lands':
        this.thud(at, 0.15)
        this.note(at, pitch(5), 0.04, h.pan, 0.9)
        this.tile(at, 0.09, h.pan, 1.5)
        break
      case 'window':
        this.thud(at, 0.22, 90, 40, 0.42)
        this.tile(at, 0.12, h.pan, 9)
        break
      case 'wave': {
        // Not every tile: enough to sound like many.
        const n = Math.floor(h.many * 5 + hash(++this.grain, 21))
        const near = 1 / (1 + (h.far / 9) ** 1.6)
        for (let i = 0; i < n; i++) {
          const r = (k: number) => hash(this.grain, k)
          this.tile(at + r(22) * over, (0.05 + 0.11 * r(23)) * near, r(24) * 1.8 - 0.9, 1 + r(25), 0.12 + 0.3 * (1 - near), 1 - near)
        }
      }
    }
  }

  /** Air going past: `speed` 0 to 1. Forgets what it was told about later. */
  wind(at: number, speed: number, slow = 0.09): void {
    const s = clamp(speed)
    for (const [param, value] of [[this.air.gain.gain, 0.5 * s ** 1.4], [this.air.band.frequency, 220 + 900 * s]] as const) {
      param.cancelScheduledValues(at)
      param.setTargetAtTime(value, at, slow)
    }
  }

  /** Changes the time of day, or with null leaves it silent. */
  day(tone: Tone | null, at: number, slow = 0.9, loud = 0.2): void {
    if (tone && !this.chords.has(tone)) this.chords.set(tone, this.chord(tone))
    for (const [name, g] of this.chords) g.gain.setTargetAtTime(name === tone ? loud : 0, at, slow)
  }
  private chord(tone: Tone): GainNode {
    const all = this.gain(0)
    const low = this.ctx.createBiquadFilter()
    low.type = 'lowpass'
    low.frequency.value = tone === 'dark' ? 420 : 1100
    all.connect(low)
    low.connect(this.out)
    const w = this.gain(0.5)
    low.connect(w).connect(this.wet)
    CHORDS[tone].forEach(([hz, loud], i) => {
      // Two of each, a hair apart: they drift in and out of step.
      for (const side of [-1, 1]) {
        const o = this.ctx.createOscillator()
        o.type = hz > 100 && hz < 200 ? 'triangle' : 'sine'
        o.frequency.value = hz
        o.detune.value = side * (2.2 + i * 0.5)
        const p = this.ctx.createStereoPanner()
        p.pan.value = side * (0.25 + 0.1 * i)
        const g = this.gain(loud / 2)
        o.connect(g).connect(p).connect(all)
        o.start()
      }
    })
    return all
  }
}
