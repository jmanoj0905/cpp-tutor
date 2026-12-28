/** The story's memory: three ints and two pointers into them. */

import { type V3, clamp, lerp, mix3 } from '../gl/math'
import { CABLE, INK, PALE, PORCELAIN, RAISED, RED, YELLOW, leap, piece, thread } from './cast'
import { ease } from './clock'
import { FACE, FACES, TOP, type ThreadSpec, type TileSpec, type WorldState } from './state'

/** As recorded; `tests/memory.test.ts` compares it with the recording. */
export const STORY = {
  values: ['10', '20', '30'],
  last: '90',
  cells: ['0x4e53080', '0x4e53084', '0x4e53088'],
  p: '0x1fff000ad0',
  best: '0x1fff000ad8',
  /** What the 10 is made of, lowest address first. */
  bytes: '0a 00 00 00',
} as const

/** Where things stand: the left cell of each. */
export interface Layout {
  cells: [number, number]
  p: [number, number]
  best: [number, number]
  /** Where on a pointer its thread starts, from its middle. */
  start: number
}
export const WIDE: Layout = { cells: [1, 2], p: [-5, 1], best: [-3, 1], start: 0.62 }
/** For a phone the pointers stand behind the ints. */
export const TALL: Layout = { cells: [1, 2], p: [2, -2], best: [4, -2], start: -0.62 }

export interface CellFace {
  rise: number
  up?: string
  under?: string
  underEm?: number
  turned?: number
  /** How yellow its other side is: it has just been written. */
  mark?: number
  glow?: number
}
export interface PointerState {
  rise: number
  /** How much of its thread is there. */
  thread: number
  /** The element it points at; a fraction is on the way to the next. */
  at?: number
  /** How much of its light its thread gives at night. */
  bright?: number
}
export interface Memory {
  layout: Layout
  cells: [CellFace, CellFace, CellFace]
  p: PointerState
  best?: PointerState
  /** 0 is day, 1 is night. */
  night?: number
  /** Colour of the field around it. */
  field?: V3
  /** 1: the block is gone and the pointers are left hanging. */
  lost?: number
  /** 1: the threads stay close to the ground, for a camera that is close too. */
  low?: number
}

export const atRest = (layout: Layout): Memory => ({
  layout,
  cells: [
    { rise: 1, up: STORY.values[0] },
    { rise: 1, up: STORY.values[1] },
    { rise: 1, up: STORY.values[2] },
  ],
  p: { rise: 1, thread: 1 },
})

/** Where on a cell's top a thread from `a` comes down: near the rim it meets first. */
function landing(a: V3, x: number, z: number, aside: number): V3 {
  const [dx, dz] = [x - a[0], z - a[2]]
  const k = 0.34 / Math.max(Math.abs(dx), Math.abs(dz))
  const long = Math.hypot(dx, dz)
  return [x - dx * k - (dz / long) * aside, RAISED + TOP, z - dz * k + (dx / long) * aside]
}

export function memory(m: Memory): Pick<WorldState, 'tiles' | 'threads' | 'calm'> {
  const { layout, night = 0, lost = 0 } = m
  const field = m.field ?? FACES[FACE.pink]!
  const tiles: TileSpec[] = []
  const threads: ThreadSpec[] = []
  const [cx, cz] = layout.cells

  m.cells.forEach((c, i) => {
    if (c.rise <= 0) return
    // Of a block that is gone, only the hole is left.
    const here = lost < 1
    const t = piece(cx + i, cz, {
      field,
      rise: c.rise,
      up: here ? c.up : undefined,
      under: here ? c.under : undefined,
      underEm: c.underEm,
      // The mark shows once the tile is on its way over.
      underneath: c.mark ? mix3(PORCELAIN, YELLOW, c.mark * clamp((c.turned ?? 0) * 6)) : undefined,
      turned: c.turned,
      front: here ? STORY.cells[i] : undefined,
      glow: (c.glow ?? 1) * night * (1 - lost),
    })
    t.at[1] -= ease.in(lost) * 1.6
    tiles.push(t)
  })

  const point = (who: PointerState, name: 'p' | 'best', aside: number) => {
    if (who.rise <= 0) return
    const [i, k] = layout[name]
    tiles.push(piece(i, k, { field, rise: who.rise, up: name, front: STORY[name], wide: 2, color: INK, ink: PALE, shine: 0.5 * night }))
    if (who.thread <= 0) return
    const a: V3 = [i + 0.5 + layout.start, ease.inOut(who.rise) * RAISED + TOP - 0.02, k]
    const at = who.at ?? 0
    const n = Math.floor(Math.min(at, 1.999))
    const f = at - n
    const [from, to] = [landing(a, cx + n, cz, aside), landing(a, cx + n + 1, cz, aside)]
    const e = ease.inOut(f)
    // It lifts while the tile under it turns.
    const room = lerp(leap(m.cells[n]!.turned ?? 0), leap(m.cells[n + 1]?.turned ?? 0), e) * (1 - lost)
    const end: V3 = [lerp(from[0], to[0], e), from[1] + Math.sin(Math.PI * e) * 0.55 + room * 1.25, lerp(from[2], to[2], e)]
    const arc = lerp(0.5 * Math.hypot(end[0] - a[0], end[2] - a[2]) + 0.25, 1.05, m.low ?? 0)
    threads.push(thread(a, end, { to: who.thread, glow: night * (who.bright ?? 1), height: arc, color: mix3(CABLE, RED, lost) }))
  }
  point(m.p, 'p', 0.1)
  if (m.best) point(m.best, 'best', -0.1)

  const calm: V3[] = [[cx + 1, cz, 4.4]]
  for (const [i, k] of [layout.p, layout.best]) calm.push([i + 0.5, k, 3.4])
  return { tiles, threads, calm }
}
