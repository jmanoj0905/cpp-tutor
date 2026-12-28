/** Time: eases, segments of a clock, and a value that follows another. */

import { clamp } from '../gl/math'

/** How far `t` is from `a` to `b`, 0 to 1. */
export const seg = (t: number, a: number, b: number): number => clamp((t - a) / (b - a))

export const ease = {
  /** Slow at both ends. */
  inOut: (t: number): number => t * t * t * (t * (t * 6 - 15) + 10),
  /** Starts at once, takes its time to land. */
  out: (t: number): number => 1 - (1 - t) ** 4,
  /** Quick away, long settle: the page's own ease. */
  settle: (t: number): number => (t >= 1 ? 1 : (1 - 2 ** (-9 * t)) / (1 - 2 ** -9)),
  /** Falls away slowly, then goes. */
  in: (t: number): number => t * t * t,
}

/** Follows `target` by the same share of the distance each second. */
export class Follow {
  target: number
  constructor(
    public value: number,
    /** Share of the distance closed a second: 11 is there in about 0.4 s. */
    private readonly speed: number,
  ) {
    this.target = value
  }
  get moving(): boolean {
    return this.value !== this.target
  }
  step(dt: number): number {
    const d = this.target - this.value
    this.value = Math.abs(d) < 1e-5 ? this.target : this.value + d * (1 - Math.exp(-this.speed * dt))
    return this.value
  }
  jump(value: number): void {
    this.value = this.target = value
  }
}
