/** The things that stand in the field: an int, a pointer, a thread. */

import { type V3, clamp, hex, mix3 } from '../gl/math'
import { ease } from './clock'
import { type Line, TOP, type ThreadSpec, type TileSpec } from './state'

export const PORCELAIN = hex('#fbf4ee')
export const INK = hex('#1c1418')
export const TYPE = hex('#120d0b')
export const PALE = hex('#ffd9e9')
export const CABLE = hex('#1d1318')
/** The app's yellow: just changed, or running now. */
export const YELLOW = hex('#ffce33')
export const RED = hex('#d6322a')

/** How far a live tile stands out of the field. */
export const RAISED = 0.44

/** How far through its jump a turning tile is. */
export const leap = (turned: number): number => Math.abs(Math.sin(Math.PI * turned))

const text = (t: string | undefined, em: number): Line | undefined => (t ? { text: t, em } : undefined)

export interface PieceOptions {
  /** 0 is a tile of the field, 1 stands out of it. */
  rise?: number
  /** What it was before it rose. */
  field: V3
  color?: V3
  ink?: V3
  glow?: number
  shine?: number
  up?: string
  under?: string
  /** Colour of the side that is down. */
  underneath?: V3
  /** How far over it is: 1 shows the other side, 2 is once round. */
  turned?: number
  front?: string
  frontEm?: number
  em?: number
  /** Size of the writing on the other side. */
  underEm?: number
  /** Cells it takes, across and towards you. */
  wide?: number
  deep?: number
}

/** One value: what it is on top, where it is on the edge that faces you.
 * `i` and `k` are its far left cell. */
export function piece(i: number, k: number, o: PieceOptions): TileSpec {
  const [wide, deep] = [o.wide ?? 1, o.deep ?? 1]
  const rise = o.rise ?? 1
  const turned = o.turned ?? 0
  const shown = clamp(rise * 2.2)
  const color = mix3(o.field, o.color ?? PORCELAIN, shown)
  const seen = rise > 0.12
  return {
    at: [i + (wide - 1) / 2, ease.inOut(clamp(rise)) * RAISED + leap(turned) * 0.55 * deep, k + (deep - 1) / 2],
    turn: -Math.PI * turned,
    half: [wide / 2 - 0.025, TOP, deep / 2 - 0.025],
    up: color,
    down: o.underneath ? mix3(o.field, o.underneath, shown) : color,
    // Thin enough to leave room for the writing on the edge.
    seam: o.underneath ? -0.12 : undefined,
    ink: mix3(color, o.ink ?? TYPE, shown),
    shine: (o.shine ?? 0) * shown,
    glow: (o.glow ?? 0) * shown,
    top: seen ? text(o.up, o.em ?? 0.4) : undefined,
    bottom: seen ? text(o.under, o.underEm ?? o.em ?? 0.4) : undefined,
    front: seen ? text(o.front, o.frontEm ?? 0.148) : undefined,
    cell: deep > 1 ? [i, k, wide, deep] : [i, k, wide],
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
    head: (o.thick ?? 0.034) * 3,
    from: o.from ?? 0,
    to: o.to ?? 1,
    color: o.color ?? CABLE,
    glow: o.glow ?? 0,
  }
}
