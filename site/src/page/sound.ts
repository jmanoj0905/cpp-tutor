/** The page's sound: what the world does, heard while it does it. */

import { clamp } from '../gl/math'
import { Ear } from '../sound/ear'
import { type Tone, Voices, pitch, windAt } from '../sound/voices'
import type { WorldState } from '../world/state'

/** Sounds begun for one picture, at most. */
const BUSY = 9

export class Sound {
  private readonly voices: Voices
  private readonly ear = new Ear()
  private last = 0
  private speed = 0
  private tone: Tone | null = null
  private pause = 0

  constructor(private readonly ctx: AudioContext) {
    this.voices = new Voices(ctx)
    this.voices.out.gain.value = 0
  }

  /** On or off, without a click in the loudspeaker. */
  turn(on: boolean): void {
    clearTimeout(this.pause)
    const { gain } = this.voices.out
    gain.cancelScheduledValues(this.ctx.currentTime)
    gain.setTargetAtTime(on ? 1 : 0, this.ctx.currentTime, 0.12)
    if (on) void this.ctx.resume()
    else this.pause = window.setTimeout(() => void this.ctx.suspend(), 700)
  }

  /** A new picture of the world is up. */
  drawn(state: WorldState): void {
    const { heard, moved } = this.ear.hear(state)
    if (this.ctx.state !== 'running') return
    const now = this.ctx.currentTime
    const past = clamp(now - this.last, 1 / 240, 1 / 15)
    this.last = now
    for (const h of heard.slice(0, BUSY)) this.voices.play(h, now, past)
    this.speed += (moved / past - this.speed) * 0.3
    this.voices.wind(now, windAt(this.speed) * 0.42)
    // Should this be the last picture for now, the air comes to rest.
    this.voices.wind(now + 0.09, 0, 0.16)
  }

  /** The chord of the time of day; null is none. */
  day(tone: Tone | null): void {
    if (tone === this.tone) return
    this.tone = tone
    this.voices.day(tone, this.ctx.currentTime, 0.8, 0.11)
  }

  /** The film's last chord, which rings on over the page. */
  arrive(): void {
    const now = this.ctx.currentTime + 0.02
    ;[0, 3, 7].forEach((n, i) => this.voices.note(now + i * 0.09, pitch(n), 0.09 - i * 0.015, i * 0.3 - 0.3, 3))
  }

  /** The player went to another step. */
  step(bad: boolean): void {
    const now = this.ctx.currentTime
    this.voices.tile(now, 0.2, 0.2, 1.6)
    if (bad) this.voices.thud(now, 0.4, 150, 48, 0.4)
  }
}
