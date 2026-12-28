/** Times of day. Every number of one can turn into the same number of another. */

import { type V3, hex, norm, scale } from '../gl/math'

export interface Mood {
  /** Behind everything: at the horizon, and up. */
  skyLow: V3
  skyHigh: V3
  /** What lights and is mirrored: from the horizon, and from above. */
  domeLow: V3
  domeHigh: V3
  keyDir: V3
  keyColor: V3
  /** A light high above, seen only in round edges. */
  overhead: number
  /** Half size of the light, and width of its shadows' edges. */
  keySize: number
  keySoft: number
  /** What the field throws back up. */
  ground: V3
  /** Live cells, and threads. */
  glow: V3
  thread: V3
  rough: number
  coat: number
  coatRough: number
  fogNear: number
  fogFar: number
  exposure: number
  vignette: number
  bloom: number
}

export const dark: Mood = {
  skyLow: hex('#111218'),
  skyHigh: hex('#050507'),
  domeLow: [0.08, 0.088, 0.13],
  domeHigh: [0.052, 0.056, 0.08],
  keyDir: norm([-0.62, 0.42, -0.72]),
  keyColor: [1.02, 1.1, 1.38],
  overhead: 2.6,
  keySize: 0.34,
  keySoft: 0.004,
  ground: scale(hex('#1b1b22'), 0.12),
  glow: scale(hex('#ffe9dc'), 0.72),
  thread: scale(hex('#ff4f9e'), 3.2),
  rough: 0.42,
  coat: 1,
  coatRough: 0.1,
  fogNear: 15,
  fogFar: 38,
  exposure: 1.15,
  vignette: 0.5,
  bloom: 0.1,
}

export const pink: Mood = {
  skyLow: hex('#ff9ac6'),
  skyHigh: hex('#ffc2dc'),
  domeLow: scale(hex('#ffb3d3'), 0.42),
  domeHigh: scale(hex('#fff3f7'), 0.66),
  keyDir: norm([-0.72, 0.46, -0.52]),
  keyColor: scale(hex('#fff1e8'), 0.95),
  overhead: 11,
  keySize: 0.22,
  keySoft: 0.0035,
  ground: scale(hex('#ff72b0'), 0.75),
  glow: [0, 0, 0],
  thread: [0, 0, 0],
  rough: 0.46,
  coat: 1,
  coatRough: 0.045,
  fogNear: 17,
  fogFar: 40,
  exposure: 1.02,
  vignette: 0.06,
  bloom: 0.02,
}

export const white: Mood = {
  ...pink,
  skyLow: hex('#f1efeb'),
  skyHigh: hex('#fbfaf8'),
  domeLow: scale(hex('#e9e6e0'), 0.45),
  domeHigh: scale(hex('#ffffff'), 0.68),
  keyColor: scale(hex('#fff3e4'), 0.8),
  ground: scale(hex('#f3f1ed'), 0.7),
  vignette: 0.03,
}

const keys = Object.keys(dark) as (keyof Mood)[]

export function mixMood(a: Mood, b: Mood, t: number): Mood {
  if (t <= 0) return a
  if (t >= 1) return b
  const o = {} as Record<string, unknown>
  for (const k of keys) {
    const [x, y] = [a[k], b[k]]
    o[k] = typeof x === 'number' ? x + ((y as number) - x) * t : x.map((v, i) => v + ((y as V3)[i]! - v) * t)
  }
  const m = o as unknown as Mood
  m.keyDir = norm(m.keyDir)
  return m
}
