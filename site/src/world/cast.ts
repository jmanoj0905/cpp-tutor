/** The things that stand in the field: an int, a pointer, a thread. */

import { type V3, hex, mix3 } from '../gl/math'
import { type Line, TOP, type ThreadSpec, type TileSpec } from './state'

export const PORCELAIN = hex('#fbf4ee')
export const INK = hex('#1c1418')
export const DARK_INK = hex('#120d0b')
export const PALE = hex('#ffd9e9')
export const CABLE = hex('#1d1318')

/** How far a live tile stands out of the field. */
export const RAISED = 0.44

export interface IntOptions {
  /** 0 is level with the field, 1 stands out of it. */
  lift?: number
  glow?: number
  value?: string
  address?: string
  /** Radians it has turned, and what is on its other side. */
  turn?: number
  under?: string
  color?: V3
  ink?: V3
}

const text = (t: string | undefined, em: number): Line | undefined => (t ? { text: t, em } : undefined)

/** One int: its value on top, its address on the edge that faces you. */
export function int(x: number, z: number, o: IntOptions = {}): TileSpec {
  const color = o.color ?? PORCELAIN
  return {
    at: [x, (o.lift ?? 1) * RAISED, z],
    turn: o.turn ?? 0,
    up: color,
    down: color,
    ink: o.ink ?? DARK_INK,
    glow: o.glow ?? 0,
    top: text(o.value, 0.4),
    bottom: text(o.under, 0.4),
    front: text(o.address, 0.148),
    cell: [Math.round(x), Math.round(z), 1],
  }
}

export interface PointerOptions {
  lift?: number
  address?: string
  color?: V3
  ink?: V3
  shine?: number
}

/** A pointer is eight bytes: two tiles in one. `i` is the left of its cells. */
export function pointer(i: number, z: number, name: string, o: PointerOptions = {}): TileSpec {
  return {
    at: [i + 0.5, (o.lift ?? 1) * RAISED, z],
    half: [0.975, TOP, 0.475],
    up: o.color ?? INK,
    ink: o.ink ?? PALE,
    shine: o.shine ?? 0,
    top: text(name, 0.4),
    front: text(o.address, 0.148),
    cell: [i, z, 2],
  }
}

export interface ThreadOptions {
  from?: number
  to?: number
  /** 0 is an ink cable, 1 is light. */
  glow?: number
  height?: number
  color?: V3
  thick?: number
}

/** The line a pointer sends out: up in an arc, down on its end. */
export function thread(a: V3, b: V3, o: ThreadOptions = {}): ThreadSpec {
  const far = Math.hypot(b[0] - a[0], b[2] - a[2])
  const h = o.height ?? 0.5 * far + 0.25
  const lean = (t: number, y: number): V3 => {
    const p = mix3(a, b, t)
    return [p[0], y, p[2]]
  }
  return {
    curve: [a, lean(0.26, a[1] + h), lean(0.54, b[1] + h * 0.88), b],
    thick: o.thick ?? 0.034,
    head: 0.1,
    from: o.from ?? 0,
    to: o.to ?? 1,
    color: o.color ?? CABLE,
    glow: o.glow ?? 0,
  }
}
