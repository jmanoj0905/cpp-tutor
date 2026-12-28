/** What there is to draw at one moment. Scenes make it, the renderer draws it. */

import { type Quat, type V3, hex } from '../gl/math'
import type { Shot } from './camera'
import type { Mood } from './moods'

/** Half height of a tile, and so the top of a tile at rest. */
export const TOP = 0.33

/** The two sides and other faces a tile of the field can have. */
export const FACE = { ink: 0, pink: 1, white: 2, blue: 3, yellow: 4 } as const
export const FACES: V3[] = ['#1a1a1d', '#ff72b0', '#f3f1ee', '#2452cc', '#f2b100'].map(hex)

/** A front that turns every tile it passes over to its other side. */
export interface Wave {
  x: number
  z: number
  /** How far the front is from its start. */
  reach: number
  /** Distance over which a tile makes its half turn. */
  width: number
  /** The side that comes up, or which one for each tile. */
  to: number | ((i: number, k: number) => number)
  /** How high a tile jumps to turn, once the front is `soft` away from its start. */
  lift: number
  soft?: number
  /** How ragged the front is, in tiles. */
  rough: number
}

/** Tiles pushed up (or down) around a place. */
export interface Bump {
  x: number
  z: number
  radius: number
  height: number
}

export interface Line {
  text: string
  /** Size of the type in tiles. */
  em: number
}

export interface TileSpec {
  at: V3
  /** Radians about the x axis, or any rotation. */
  turn?: number | Quat
  half?: V3
  round?: number
  up: V3
  down?: V3
  coat?: number
  /** Height of the join between its two layers. */
  seam?: number
  glow?: number
  ink?: V3
  /** How much of its own light the writing gives. */
  shine?: number
  top?: Line
  bottom?: Line
  front?: Line
  /** How deep the writing is cut. */
  engrave?: number
  /** The first field cell it stands in and how many it takes: they stay empty. */
  cell?: [i: number, k: number, wide: number, deep?: number]
}

export interface ThreadSpec {
  /** Start, two handles, end. */
  curve: [V3, V3, V3, V3]
  thick: number
  head: number
  /** The part that is there: a thread grows by moving `to`. */
  from: number
  to: number
  color: V3
  /** 0 is a cable, 1 is light. */
  glow: number
}

/** The app's window as a tile. */
export interface SlabSpec {
  at: V3
  turn: Quat
  half: V3
  /** The pictures on its two sides. */
  front: string
  back: string
}

export interface WorldState {
  shot: Shot
  /** Nothing closer than this is drawn. */
  near?: number
  /** How many times further off than usual the mist begins, and is complete. */
  air?: [number, number]
  /** Over the field behind the page's words the mist is thicker: their right
   * and lower edge, 0 to 1, and how much. */
  veil?: [right: number, bottom: number, thick: number]
  mood: Mood
  /** The side up where no wave has been. */
  face: number
  /** Oldest first. */
  waves: Wave[]
  bumps: Bump[]
  /** Places where the field lies flat: x, z, radius. */
  calm: V3[]
  tiles: TileSpec[]
  threads: ThreadSpec[]
  slab?: SlabSpec
  /** What the shadows cover: middle and half width. */
  lit: { at: V3; size: number }
}
