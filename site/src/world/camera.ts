/** Where the camera is, how it frames things and how it gets about. */

import { type V3, cross, dot, norm, sub } from '../gl/math'

export interface Shot {
  /** The point it turns round. In the middle of the picture when `shift` is 0. */
  at: V3
  /** Radians. 0 looks along -z; positive goes round to the right. */
  yaw: number
  /** Radians above the ground. */
  pitch: number
  dist: number
  /** Vertical field of view in degrees. */
  fov: number
  /** Slides the picture without turning the camera, in screen halves. */
  shift: [number, number]
  /** Radius of the lens: 0 has everything sharp. */
  lens: number
  /** How far behind `at` it is sharp. */
  focus: number
  /** The part of the screen that counts, 0 to 1 from the upper left. */
  rect?: Framing['rect']
}

export function basis(s: Shot): { right: V3; up: V3; back: V3 } {
  const [cy, sy, cp, sp] = [Math.cos(s.yaw), Math.sin(s.yaw), Math.cos(s.pitch), Math.sin(s.pitch)]
  const back: V3 = [sy * cp, sp, cy * cp]
  const right: V3 = [cy, 0, -sy]
  return { right, up: cross(back, right), back }
}

export function eye(s: Shot): V3 {
  const { back } = basis(s)
  return [s.at[0] + back[0] * s.dist, s.at[1] + back[1] * s.dist, s.at[2] + back[2] * s.dist]
}

export const halfHeight = (fov: number): number => Math.tan((fov * Math.PI) / 360)

/** Where a point lands on the screen: -1 to 1, up is positive, then its depth. */
export function project(s: Shot, aspect: number, p: V3): V3 {
  const { right, up, back } = basis(s)
  const d = sub(p, eye(s))
  const z = -dot(d, back)
  const h = halfHeight(s.fov)
  return [dot(d, right) / (z * h * aspect) + s.shift[0], dot(d, up) / (z * h) + s.shift[1], z]
}

/** What lies at height `y` under a point of the screen, if anything does. */
export function ground(s: Shot, aspect: number, px: number, py: number, y: number): V3 | null {
  const { right, up, back } = basis(s)
  const from = eye(s)
  const h = halfHeight(s.fov)
  const [a, b] = [(px - s.shift[0]) * h * aspect, (py - s.shift[1]) * h]
  const d: V3 = [right[0] * a + up[0] * b - back[0], right[1] * a + up[1] * b - back[1], right[2] * a + up[2] * b - back[2]]
  const t = (y - from[1]) / d[1]
  return d[1] < -1e-3 && t > 0 ? [from[0] + d[0] * t, y, from[2] + d[2] * t] : null
}

/** The shot that shows, at `view`, what `object-fit: cover` and this
 * `object-position` show of a film. */
export function coverShot({ rect: _, ...s }: Shot, film: number, view: number, [ox, oy]: readonly [number, number] = [0.5, 0.5]): Shot {
  if (view <= film) {
    const seen = view / film
    return { ...s, shift: [(s.shift[0] + (1 - seen) * (1 - 2 * ox)) / seen, s.shift[1]] }
  }
  const seen = film / view
  const fov = (Math.atan(halfHeight(s.fov) * seen) * 360) / Math.PI
  return { ...s, fov, shift: [s.shift[0], (s.shift[1] + (1 - seen) * (2 * oy - 1)) / seen] }
}

export interface Framing {
  /** Two opposite corners of what has to be in the picture. */
  box: [V3, V3]
  /** Left, top, right, bottom, 0 to 1 from the upper left. */
  rect: readonly [number, number, number, number]
  yaw: number
  pitch: number
  fov: number
  lens?: number
  focus?: number
  /** The part that words must not lie on, where that is more than `rect`. */
  keep?: Framing['rect']
}

/** The closest shot that keeps the box inside its part of the screen. */
export function frameShot(f: Framing, aspect: number): Shot {
  const [a, b] = f.box
  const at: V3 = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2]
  const s: Shot = { at, yaw: f.yaw, pitch: f.pitch, dist: 1, fov: f.fov, shift: [0, 0], lens: f.lens ?? 0, focus: f.focus ?? 0 }
  const corners: V3[] = []
  for (let i = 0; i < 8; i++) corners.push([f.box[i & 1]![0], f.box[(i >> 1) & 1]![1], f.box[(i >> 2) & 1]![2]])
  const [w, h] = [(f.rect[2] - f.rect[0]) * 2, (f.rect[3] - f.rect[1]) * 2]
  const bounds = () => {
    const r = [Infinity, Infinity, -Infinity, -Infinity]
    for (const c of corners) {
      const p = project(s, aspect, c)
      if (p[2] < 0.05) return null
      r[0] = Math.min(r[0]!, p[0])
      r[1] = Math.min(r[1]!, p[1])
      r[2] = Math.max(r[2]!, p[0])
      r[3] = Math.max(r[3]!, p[1])
    }
    return r as [number, number, number, number]
  }
  let [near, far] = [0.05, 4000]
  for (let i = 0; i < 60; i++) {
    s.dist = Math.sqrt(near * far)
    const r = bounds()
    if (r && r[2] - r[0] <= w && r[3] - r[1] <= h) far = s.dist
    else near = s.dist
  }
  s.dist = far
  const r = bounds()!
  s.shift = [f.rect[0] + f.rect[2] - 1 - (r[0] + r[2]) / 2, 1 - f.rect[1] - f.rect[3] - (r[1] + r[3]) / 2]
  s.rect = f.keep ?? f.rect
  return s
}

/** Words at the upper left of the screen: their right and lower edge, 0 to 1. */
export type Block = readonly [right: number, bottom: number]

/** The same picture, smaller, so that what it was framed for is clear of the
 * words: below them, or beside them where that leaves it larger. */
export function clear(s: Shot, [right, bottom]: Block): Shot {
  if (!s.rect || s.rect[0] >= right || s.rect[1] >= bottom) return s
  const [l, t, r, b] = s.rect
  const edge = Math.max(r, 0.96)
  const [below, beside] = [(b - bottom) / (b - t), (edge - right) / (r - l)]
  const size = Math.max(0.42, below, beside)
  // The point that stays where it is, or goes to the edge of the screen.
  const [fx, fy] = beside > below ? [r, (t + b) / 2] : [(l + r) / 2, b]
  const x = beside > below ? edge : fx
  const from = [2 * fx - 1, 1 - 2 * fy] as const
  return {
    ...s,
    fov: (Math.atan(halfHeight(s.fov) / size) * 360) / Math.PI,
    shift: [2 * x - 1 + (s.shift[0] - from[0]) * size, from[1] + (s.shift[1] - from[1]) * size],
    rect: [x - (fx - l) * size, fy - (fy - t) * size, x + (r - fx) * size, fy + (b - fy) * size],
  }
}

/** For a picture that goes on below the screen, as under a phone's toolbar:
 * the shot is for the upper `share` of it. */
export function taller(s: Shot, share: number): Shot {
  if (share >= 1) return s
  return { ...s, fov: (Math.atan(halfHeight(s.fov) / share) * 360) / Math.PI, shift: [s.shift[0], 1 - (1 - s.shift[1]) * share] }
}

const flat = (s: Shot): number[] => [...s.at, s.yaw, s.pitch, Math.log(s.dist), s.fov, ...s.shift, s.lens, s.focus]
const unflat = (n: number[]): Shot => ({
  at: [n[0]!, n[1]!, n[2]!],
  yaw: n[3]!,
  pitch: n[4]!,
  dist: Math.exp(n[5]!),
  fov: n[6]!,
  shift: [n[7]!, n[8]!],
  lens: n[9]!,
  focus: n[10]!,
})

export interface Key {
  u: number
  shot: Shot
}

/** A smooth way through the keys that never overshoots one. Two keys with the
 * same shot are a rest. */
export function shotPath(keys: readonly Key[]): (u: number) => Shot {
  const u = keys.map((k) => k.u)
  const y = keys.map((k) => flat(k.shot))
  const n = keys.length
  const slope = y.slice(0, -1).map((row, i) => row.map((v, j) => (y[i + 1]![j]! - v) / (u[i + 1]! - u[i]!)))
  // Fritsch and Carlson: flat where the direction turns, else the harmonic mean.
  const speed = y.map((row, i) =>
    row.map((_, j) => {
      if (i === 0 || i === n - 1) return 0
      const [a, b] = [slope[i - 1]![j]!, slope[i]![j]!]
      if (a * b <= 0) return 0
      const [ha, hb] = [u[i]! - u[i - 1]!, u[i + 1]! - u[i]!]
      return (3 * (ha + hb)) / ((2 * hb + ha) / a + (hb + 2 * ha) / b)
    }),
  )
  return (at) => {
    if (at <= u[0]!) return keys[0]!.shot
    if (at >= u[n - 1]!) return keys[n - 1]!.shot
    let i = 0
    while (at > u[i + 1]!) i++
    const h = u[i + 1]! - u[i]!
    const t = (at - u[i]!) / h
    const [t2, t3] = [t * t, t * t * t]
    const [a, b, c, d] = [2 * t3 - 3 * t2 + 1, (t3 - 2 * t2 + t) * h, -2 * t3 + 3 * t2, (t3 - t2) * h]
    return unflat(y[i]!.map((v, j) => a * v + b * speed[i]![j]! + c * y[i + 1]![j]! + d * speed[i + 1]![j]!))
  }
}

export const mixShot = (a: Shot, b: Shot, t: number): Shot => {
  const [x, y] = [flat(a), flat(b)]
  return unflat(x.map((v, i) => v + (y[i]! - v) * t))
}

export const aim = (from: V3, at: V3): Pick<Shot, 'at' | 'yaw' | 'pitch' | 'dist'> => {
  const d = sub(from, at)
  const dist = Math.hypot(...d)
  const n = norm(d)
  return { at, yaw: Math.atan2(n[0], n[2]), pitch: Math.asin(n[1]), dist }
}
