/** The endless field: where each tile is, and which of them are in view. */

import { hash } from '../gl/math'
import { type Shot, basis, eye, halfHeight } from './camera'
import { TOP, type WorldState } from './state'

export type Cells = Pick<WorldState, 'face' | 'waves' | 'bumps' | 'calm'>

export interface CellState {
  lift: number
  /** Radians about x while a tile turns, 0 at rest. */
  turn: number
  up: number
  down: number
}

/** Mostly level, with here and there a tile that stands out. */
function rest(i: number, k: number): number {
  const h = hash(i, k, 1)
  const fine = (hash(i, k, 2) - 0.5) * 0.024
  if (h > 0.965) return 0.08 + hash(i, k, 3) * 0.13
  if (h < 0.02) return -0.05
  return fine
}

const cell: CellState = { lift: 0, turn: 0, up: 0, down: 0 }

/** One tile. The object is reused: read it before asking for the next. */
function read(s: Cells, x: number, z: number, i: number, k: number): CellState {
  let lift = rest(i, k)
  for (const [cx, cz, r] of s.calm) {
    const d = Math.hypot(x - cx, z - cz) / r
    if (d < 1) lift *= d < 0.6 ? 0 : (d - 0.6) / 0.4
  }
  let [up, down, turn] = [s.face, s.face, 0]
  for (const w of s.waves) {
    const d = Math.hypot(x - w.x, (z - w.z) * 1.05) + (hash(i, k, 5) - 0.5) * w.rough
    const t = (w.reach - d) / w.width
    if (t <= 0) continue
    // A front that meets a turning tile takes it from the side it was going to.
    up = down
    down = typeof w.to === 'function' ? w.to(i, k) : w.to
    if (t >= 1) {
      up = down
      turn = 0
      continue
    }
    const e = t * t * (3 - 2 * t)
    turn = -Math.PI * e
    const full = w.soft ? Math.min(1, 0.4 + (0.6 * d) / w.soft) : 1
    lift += Math.sin(Math.PI * e) * w.lift * full
  }
  for (const b of s.bumps) {
    const d = ((x - b.x) ** 2 + (z - b.z) ** 2) / (b.radius * b.radius)
    if (d < 6) lift += b.height * Math.exp(-d * 1.6)
  }
  cell.lift = lift
  cell.turn = turn
  cell.up = up
  cell.down = down
  return cell
}

export const cellAt = (s: Cells, i: number, k: number): CellState => ({ ...read(s, i, k, i, k) })

/** Numbers a tile takes: centre, turn; half width, sides, shade; neighbours. */
export const FIELD_FLOATS = 12

class List {
  count = 0
  readonly data: Float32Array
  constructor(room: number) {
    this.data = new Float32Array(room * FIELD_FLOATS)
  }
}

const NEAR = 15

export class Field {
  /** Close enough to show round edges, further away, and throwing a shadow. */
  readonly near: List
  readonly far: List
  readonly casting: List
  private lifts = new Float32Array(0)

  constructor(private readonly room: number) {
    this.near = new List(room)
    this.far = new List(room)
    this.casting = new List(Math.ceil(room / 2))
  }

  static key(i: number, k: number): number {
    return (k + 4096) * 16384 + (i + 8192)
  }

  /** `holes`: cells taken by something else, and how high its top is. */
  collect(s: Cells, shot: Shot, aspect: number, reach: number, holes: Map<number, number>): void {
    this.near.count = this.far.count = this.casting.count = 0
    const from = eye(shot)
    const { right, up, back } = basis(shot)
    const hh = halfHeight(shot.fov)
    const hw = hh * aspect
    // The sides of what the camera sees, as `n . (p - eye) >= 0`.
    const side = (kx: number, ky: number, kz: number): [number, number, number] => [
      right[0] * kx + up[0] * ky - back[0] * kz,
      right[1] * kx + up[1] * ky - back[1] * kz,
      right[2] * kx + up[2] * ky - back[2] * kz,
    ]
    const planes = [
      side(1, 0, hw * (1 + shot.shift[0])),
      side(-1, 0, hw * (1 - shot.shift[0])),
      side(0, 1, hh * (1 + shot.shift[1])),
      side(0, -1, hh * (1 - shot.shift[1])),
    ].map((n) => {
      const l = Math.hypot(...n)
      return n.map((v) => v / l) as [number, number, number]
    })
    // What a row shows between its left and right ends, with room for a tile
    // that is in the air.
    const slack = 1.5
    const span = (z: number): [number, number] => {
      const dz = z - from[2]
      const far = reach * reach - dz * dz
      if (far <= 0) return [1, 0]
      let [a, b] = [from[0] - Math.sqrt(far), from[0] + Math.sqrt(far)]
      for (const n of planes) {
        const c = n[2] * dz - n[1] * from[1] + slack
        if (Math.abs(n[0]) < 1e-6) {
          if (c < 0) return [1, 0]
        } else if (n[0] > 0) a = Math.max(a, from[0] - c / n[0])
        else b = Math.min(b, from[0] - c / n[0])
      }
      return [Math.ceil(a - 0.5), Math.floor(b + 0.5)]
    }

    // The rows between the nearest and the furthest ground on the edge of the
    // picture, nearest first.
    let [behind, ahead] = [Infinity, -Infinity]
    for (let n = 0; n < 32; n++) {
      const [e, t] = [n >> 3, (n & 7) / 4 - 1]
      const [px, py] = e === 0 ? [t, -1] : e === 1 ? [1, t] : e === 2 ? [-t, 1] : [-1, -t]
      const [a, b] = [(px! - shot.shift[0]) * hw, (py! - shot.shift[1]) * hh]
      const [x, y, z] = [0, 1, 2].map((i) => right[i]! * a + up[i]! * b - back[i]!) as [number, number, number]
      const flat = Math.hypot(x, z) || 1e-6
      const far = y < -1e-4 ? Math.min(reach, ((from[1] + 1) / -y) * flat) : reach
      behind = Math.min(behind, from[2] + (z / flat) * far)
      ahead = Math.max(ahead, from[2] + (z / flat) * far)
    }
    const step = back[2] >= 0 ? -1 : 1
    const first = step < 0 ? Math.ceil(ahead) + 3 : Math.floor(behind) - 3
    const rows = Math.ceil(ahead) - Math.floor(behind) + 6
    let width = 0
    let low = Infinity
    const spans: [number, number][] = []
    for (let r = 0; r <= rows; r++) {
      const sp = span(first + r * step)
      spans.push(sp)
      if (sp[1] >= sp[0]) {
        low = Math.min(low, sp[0])
        width = Math.max(width, sp[1])
      }
    }
    if (low === Infinity) return
    low -= 3
    const cols = width - low + 5
    const need = cols * (rows + 3)
    if (this.lifts.length < need) this.lifts = new Float32Array(need)
    const lifts = this.lifts

    // Heights first: a tile needs its neighbours'. Pairs share one.
    const paired = (i: number, k: number) => {
      const p = i & ~1
      return hash(p, k, 7) < 0.15 && !holes.has(Field.key(p, k)) && !holes.has(Field.key(p + 1, k))
    }
    for (let r = -1; r <= rows + 1; r++) {
      const k = first + r * step
      const around = [r - 1, r, r + 1].map((q) => spans[q]).filter((q) => q && q[1] >= q[0]) as [number, number][]
      if (!around.length) continue
      const a = Math.min(...around.map((q) => q[0])) - 2
      const b = Math.max(...around.map((q) => q[1])) + 2
      for (let i = Math.max(a, low); i <= Math.min(b, low + cols - 1); i++) {
        const taken = holes.get(Field.key(i, k))
        let top: number
        if (taken !== undefined) top = taken
        else {
          const p = paired(i, k)
          const c = read(s, p ? (i & ~1) + 0.5 : i, k, p ? i & ~1 : i, k)
          // A tile in the air leaves its place open.
          top = c.lift > TOP * 2 ? -TOP : c.lift + TOP
        }
        lifts[(r + 1) * cols + i - low] = top
      }
    }

    for (let r = 0; r <= rows; r++) {
      const k = first + r * step
      const [a, b] = spans[r]!
      for (let i = a; i <= b; i++) {
        if (holes.has(Field.key(i, k))) continue
        const pair = paired(i, k)
        if (pair && i & 1 && i > a) continue
        const id = pair ? i & ~1 : i
        const x = pair ? id + 0.5 : i
        const c = read(s, x, k, id, k)
        const d = Math.hypot(x - from[0], from[1], k - from[2])
        const list = d < NEAR ? this.near : this.far
        if (this.near.count + this.far.count >= this.room) return
        const at = (r + 1) * cols + id - low
        const o = list.count++ * FIELD_FLOATS
        const n = list.data
        n[o] = x
        n[o + 1] = c.lift
        n[o + 2] = k
        n[o + 3] = c.turn
        n[o + 4] = pair ? 0.975 : 0.475
        n[o + 5] = c.up
        n[o + 6] = c.down
        n[o + 7] = 0.965 + hash(id, k, 9) * 0.07
        n[o + 8] = lifts[at - 1]!
        n[o + 9] = lifts[at + (pair ? 2 : 1)]!
        n[o + 10] = lifts[at + (step < 0 ? cols : -cols)]!
        n[o + 11] = lifts[at + (step < 0 ? -cols : cols)]!
        if ((c.turn !== 0 || c.lift > 0.05) && d < 34 && this.casting.count * FIELD_FLOATS < this.casting.data.length) {
          this.casting.data.set(n.subarray(o, o + FIELD_FLOATS), this.casting.count++ * FIELD_FLOATS)
        }
      }
    }
  }

  /** The top of the field at a cell, for something that stands among it. */
  static top(s: Cells, i: number, k: number, holes: Map<number, number>): number {
    const taken = holes.get(Field.key(i, k))
    if (taken !== undefined) return taken
    const c = read(s, i, k, i, k)
    return c.lift > TOP * 2 ? -TOP : c.lift + TOP
  }
}
