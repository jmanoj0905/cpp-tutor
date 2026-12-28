/** Beats 14 to 16, at night: how it works, the film again, and its maker. */

import { type V3, mix3 } from '../../gl/math'
import { type Shot, frameShot } from '../camera'
import { INK, PALE, RAISED, piece, thread } from '../cast'
import { ease, seg } from '../clock'
import { type Cut, layoutOf } from '../landing'
import { type Layout, atRest, memory } from '../memory'
import type { Part } from '../part'
import { TOP } from '../state'

export const MADE_AT: [number, number] = [38, -188]
export const FILM_AT: [number, number] = [46, -224]
export const MAKER_AT: [number, number] = [42, -254]

const MADE = [
  { name: 'recorder', of: 'gcc + valgrind' },
  { name: 'engine', of: 'rust' },
  { name: 'app', of: 'egui + wgpu' },
] as const
/** The far left cell of each part. */
const PLACES: Record<Cut, readonly (readonly [number, number])[]> = {
  wide: [[0, 0], [8, -1], [16, -2]],
  tall: [[0, 0], [2, 5], [0, 10]],
}
const HIGH = RAISED + TOP

export function made(u: number, cut: Cut, field: V3): Part {
  const at = PLACES[cut].map(([x, z]) => [MADE_AT[0] + x, MADE_AT[1] + z] as const)
  const tiles = MADE.flatMap(({ name, of }, n) => {
    const rise = ease.out(seg(u, 13.68 + n * 0.1, 13.8 + n * 0.09))
    if (rise <= 0) return []
    return piece(at[n]![0], at[n]![1], { field, rise, wide: 4, deep: 2, glow: 0.8, up: name, em: 0.66, front: of, frontEm: 0.27 })
  })
  const threads = MADE.slice(1).flatMap((_, n) => {
    const to = ease.inOut(seg(u, 13.76 + n * 0.1, 13.88 + n * 0.1))
    if (to <= 0) return []
    const [[ax, az], [bx, bz]] = [at[n]!, at[n + 1]!]
    // Out of one side and into the next, clear of the names.
    const [a, b]: V3[] =
      cut === 'wide'
        ? [[ax + 3.28, HIGH - 0.02, az + 0.5], [bx - 0.3, HIGH, bz + 0.5]]
        : bx > ax
          ? [[ax + 3.28, HIGH - 0.02, az + 0.5], [bx + 2.6, HIGH, bz - 0.3]]
          : [[ax - 0.28, HIGH - 0.02, az + 0.5], [bx + 0.7, HIGH, bz - 0.3]]
    return thread(a, b, { to, glow: 1, thick: 0.05, height: 1.5 })
  })
  const [w, d] = cut === 'wide' ? [20, 0] : [6, 12]
  return { tiles, threads, calm: [[MADE_AT[0] + w / 2, MADE_AT[1] + d / 2, (Math.max(w, d) / 2 + 2) / 0.6]] }
}

/** The memory of the film, somewhere else. */
export const filmLayout = (cut: Cut): Layout => {
  const l = layoutOf(cut)
  const move = ([i, k]: [number, number]): [number, number] => [i + FILM_AT[0], k + FILM_AT[1]]
  return { cells: move(l.cells), p: move(l.p), best: move(l.best), start: l.start }
}

/** The night of the film, as it comes on there. */
export function filmed(u: number, cut: Cut, field: V3): Part {
  const rest = atRest(filmLayout(cut))
  const up = (n: number) => ease.out(seg(u, 14.62 + n * 0.07, 14.8 + n * 0.07))
  return memory({
    ...rest,
    cells: rest.cells.map((c, n) => ({ ...c, rise: up(n + 1), glow: seg(u, 14.7 + n * 0.07, 14.84 + n * 0.07) })) as typeof rest.cells,
    p: { rise: up(0), thread: ease.inOut(seg(u, 14.78, 14.97)) },
    night: 1,
    field,
  })
}

export function maker(u: number, cut: Cut, field: V3): Part {
  const [x, z] = MAKER_AT
  const [i, k] = cut === 'wide' ? [x + 7, z - 1] : [x + 1, z + 4]
  const [first, second] = [ease.out(seg(u, 15.62, 15.8)), ease.out(seg(u, 15.76, 15.94))]
  const tiles = []
  if (first > 0) tiles.push(piece(x, z, { field, rise: first, wide: 2, color: INK, ink: PALE, shine: 0.5, up: 'maker', em: 0.42 }))
  if (second > 0) tiles.push(piece(i, k, { field, rise: second, wide: 4, deep: 2, glow: 0.8, up: 'Manoj J', em: 0.78 }))
  const to = ease.inOut(seg(u, 15.72, 15.95))
  const [a, b]: V3[] =
    cut === 'wide'
      ? [[x + 1.2, HIGH - 0.02, z], [i - 0.3, HIGH, k + 0.5]]
      : [[x + 1.2, HIGH - 0.02, z + 0.1], [i + 1.7, HIGH, k - 0.3]]
  const threads = to > 0 ? [thread(a, b, { to, glow: 1, thick: 0.05, height: 1.6 })] : []
  return { tiles, threads, calm: [[x + 4, z + 1, 14]] }
}

export function madeShots(cut: Cut, aspect: number): Shot[] {
  const wide = cut === 'wide'
  const box = ([x, z]: [number, number], a: V3, b: V3): [V3, V3] => [[x + a[0], a[1], z + a[2]], [x + b[0], b[1], z + b[2]]]
  const l = filmLayout(cut)
  const film: [V3, V3] = [
    [Math.min(l.p[0], l.cells[0]) - 0.6, 0, Math.min(l.p[1], l.cells[1]) - 0.6],
    [Math.max(l.p[0] + 1, l.cells[0] + 2) + 0.6, 2.2, Math.max(l.p[1], l.cells[1]) + 0.6],
  ]
  return wide
    ? [
        frameShot({ box: box(MADE_AT, [-0.6, 0, -2.6], [19.6, 2, 1.6]), rect: [0.06, 0.46, 0.95, 0.95], yaw: -0.3, pitch: 0.42, fov: 28, lens: 0.06 }, aspect),
        frameShot({ box: film, rect: [0.3, 0.52, 0.96, 0.96], yaw: 0.3, pitch: 0.36, fov: 28, lens: 0.07 }, aspect),
        frameShot({ box: box(MAKER_AT, [-0.6, 0, -1.6], [10.6, 2, 0.6]), rect: [0.24, 0.45, 0.94, 0.92], yaw: -0.34, pitch: 0.38, fov: 28, lens: 0.06 }, aspect),
      ]
    : [
        frameShot({ box: box(MADE_AT, [-0.6, 0, -0.6], [5.6, 2, 11.6]), rect: [0.08, 0.42, 0.92, 0.95], yaw: 0.14, pitch: 0.5, fov: 30, lens: 0.05 }, aspect),
        frameShot({ box: film, rect: [0.06, 0.54, 0.94, 0.95], yaw: 0.18, pitch: 0.46, fov: 30, lens: 0.05 }, aspect),
        frameShot({ box: box(MAKER_AT, [-0.6, 0, -0.6], [4.6, 2, 5.6]), rect: [0.12, 0.42, 0.88, 0.92], yaw: 0.2, pitch: 0.46, fov: 30, lens: 0.05 }, aspect),
      ]
}

/** What the shadows cover at each of the three. */
export const madeLit = (cut: Cut): { at: V3; size: number }[] => {
  const wide = cut === 'wide'
  const [[mx, mz], [fx, fz], [kx, kz]] = [MADE_AT, FILM_AT, MAKER_AT]
  return [
    { at: wide ? [mx + 10, 0, mz] : [mx + 3, 0, mz + 5], size: wide ? 12 : 9 },
    { at: [fx, 0, fz + 1], size: 8.5 },
    { at: mix3([kx, 0, kz], [kx + 9, 0, kz], 0.5), size: 8 },
  ]
}
