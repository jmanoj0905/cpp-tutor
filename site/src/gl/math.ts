/** The little maths the world needs. Matrices are column-major. */

export type V3 = [number, number, number]
export type Mat4 = Float32Array

export const TAU = Math.PI * 2
export const clamp = (x: number, a = 0, b = 1): number => (x < a ? a : x > b ? b : x)
export const lerp = (a: number, b: number, t: number): number => a + (b - a) * t
export const mix3 = (a: V3, b: V3, t: number): V3 => [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
export const add = (a: V3, b: V3): V3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
export const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
export const scale = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k]
export const dot = (a: V3, b: V3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
export const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
export const norm = (a: V3): V3 => scale(a, 1 / (Math.hypot(...a) || 1))

/** A fixed random number in 0..1 for a place on the field. */
export function hash(i: number, k: number, salt = 0): number {
  let h = Math.imul(i | 0, 0x27d4eb2d) ^ Math.imul(k | 0, 0x165667b1) ^ Math.imul(salt | 0, 0x9e3779b1)
  h = Math.imul(h ^ (h >>> 15), 0x85ebca6b)
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35)
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296
}

/** Points on a cubic Bézier curve. */
export function bezier(p: readonly V3[], t: number): V3 {
  const s = 1 - t
  const [a, b, c, d] = [s * s * s, 3 * s * s * t, 3 * s * t * t, t * t * t]
  const at = (i: 0 | 1 | 2) => a * p[0]![i] + b * p[1]![i] + c * p[2]![i] + d * p[3]![i]
  return [at(0), at(1), at(2)]
}

/** sRGB hex to linear light. */
export function hex(s: string): V3 {
  const n = parseInt(s.slice(1), 16)
  const f = (x: number) => {
    const v = x / 255
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
  }
  return [f((n >> 16) & 255), f((n >> 8) & 255), f(n & 255)]
}

export function multiply(out: Mat4, a: Mat4, b: Mat4): Mat4 {
  for (let c = 0; c < 4; c++) {
    const [x, y, z, w] = [b[c * 4]!, b[c * 4 + 1]!, b[c * 4 + 2]!, b[c * 4 + 3]!]
    for (let r = 0; r < 4; r++) out[c * 4 + r] = a[r]! * x + a[4 + r]! * y + a[8 + r]! * z + a[12 + r]! * w
  }
  return out
}

/** World to camera, looking from `from` along `-back` with `right` and `up`. */
export function view(out: Mat4, from: V3, right: V3, up: V3, back: V3): Mat4 {
  out.set([
    right[0], up[0], back[0], 0,
    right[1], up[1], back[1], 0,
    right[2], up[2], back[2], 0,
    -dot(right, from), -dot(up, from), -dot(back, from), 1,
  ])
  return out
}

/** A frustum given by its half sizes one unit away, its centre moved by `cx, cy`. */
export function frustum(out: Mat4, hw: number, hh: number, cx: number, cy: number, near: number, far: number): Mat4 {
  out.fill(0)
  out[0] = 1 / hw
  out[5] = 1 / hh
  out[8] = cx / hw
  out[9] = cy / hh
  out[10] = -(far + near) / (far - near)
  out[11] = -1
  out[14] = (-2 * far * near) / (far - near)
  return out
}

export function orthographic(out: Mat4, half: number, near: number, far: number): Mat4 {
  out.fill(0)
  out[0] = 1 / half
  out[5] = 1 / half
  out[10] = -2 / (far - near)
  out[14] = -(far + near) / (far - near)
  out[15] = 1
  return out
}
