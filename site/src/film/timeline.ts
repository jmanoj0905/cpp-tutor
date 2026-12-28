/** The film: what there is to see at each moment. */

import { type V3, bezier, clamp, lerp, mix3, scale } from '../gl/math'
import { type Key, type Shot, basis, eye, frameShot, shotPath } from '../world/camera'
import { ease, seg } from '../world/clock'
import { CUTS, type Cut, landing, landingShot, layoutOf, litBy } from '../world/landing'
import { type CellFace, STORY, memory } from '../world/memory'
import { dark, mixMood, pink } from '../world/moods'
import { FACE, FACES, type WorldState } from '../world/state'
import { ADVANCE, DOT, LEADING, type Plate } from './plate'

export const FILM = {
  seconds: 10.5,
  fps: 60,
  /** From here on nothing moves: the page takes over. */
  join: 10,
  typed: 0.65,
  landed: 6.1,
} as const

export interface Caption {
  from: number
  to: number
  /** A line of programs/story.cpp. */
  code: string
}
const WRITES = [3.0, 3.42, 3.84]
export const captions: Caption[] = [
  { from: 2.3, to: 2.94, code: 'int* p = new int[3];' },
  { from: 2.94, to: 3.36, code: 'p[0] = 10;' },
  { from: 3.36, to: 3.78, code: 'p[1] = 20;' },
  { from: 3.78, to: 4.6, code: 'p[2] = 30;' },
]

export interface FilmState extends WorldState {
  plate?: Plate
}

const PLATE = { y: 34, thin: 0.2, deep: 1.1 }
/** The fall: closing in on the dot, through it, down and level. */
const CLOSE = 0.85
const THROUGH = 1.86
const LEVEL = 2.85

interface Script {
  lines: string[]
  em: number
  /** From above the plate to the cells, up to `LEVEL`. */
  fall: (t: number) => Shot
  path: (t: number) => Shot
  dot: [number, number]
  yaw: number
}

function script(cut: Cut): Script {
  const aspect = CUTS[cut].aspect
  const layout = layoutOf(cut)
  const [cx, cz] = layout.cells
  const [px, pz] = layout.p
  const wide = cut === 'wide'
  const cells: [V3, V3] = [[cx - 0.6, 0, cz - 0.6], [cx + 2.6, 1.3, cz + 0.6]]
  const close = frameShot({ box: cells, rect: wide ? [0.27, 0.3, 0.73, 0.74] : [0.08, 0.4, 0.92, 0.72], yaw: wide ? 0.12 : 0.1, pitch: wide ? 0.33 : 0.42, fov: 26, lens: 0.045 }, aspect)
  const later: Shot = { ...close, dist: close.dist * 0.955, yaw: close.yaw + 0.03 }
  const both: [V3, V3] = [[Math.min(px, cx) - 0.4, 0, Math.min(pz, cz) - 0.5], [cx + 2.5, wide ? 2.3 : 2.6, Math.max(pz, cz) + 0.5]]
  const leave = frameShot({ box: both, rect: wide ? [0.1, 0.24, 0.9, 0.86] : [0.08, 0.26, 0.92, 0.8], yaw: wide ? -0.62 : 0.3, pitch: wide ? 0.27 : 0.42, fov: 27, lens: 0.06 }, aspect)
  const hit = frameShot(
    { box: [[cx - (wide ? 1.9 : 0.9), 0, cz - (wide ? 0.8 : 1.6)], [cx + 2.5, 1.9, cz + 0.6]], rect: wide ? [0.2, 0.18, 0.84, 0.82] : [0.08, 0.3, 0.92, 0.76], yaw: wide ? -0.34 : 0.22, pitch: wide ? 0.33 : 0.46, fov: 27, lens: 0.07 },
    aspect,
  )
  const nearer: Shot = { ...hit, dist: hit.dist * 0.97, yaw: hit.yaw + 0.02 }
  const keys: Key[] = [
    { u: LEVEL, shot: close },
    { u: 4.25, shot: later },
    { u: 5.0, shot: leave },
    { u: FILM.landed, shot: hit },
    { u: 6.5, shot: nearer },
    { u: 9.75, shot: landingShot(cut) },
  ]

  // The fall: it closes in on the dot at a steady pace, slips through, drops
  // and levels out in front of the cells.
  const end = eye(close)
  const { back } = basis(close)
  const flat = Math.hypot(back[0], back[2])
  const way: [number, number] = [-back[0] / flat, -back[2] / flat]
  const [em, lines] = wide ? [4, ['int* p = new int[3];']] : [2.7, ['int* p =', 'new int[3];']]
  const along: [number, number] = [Math.cos(close.yaw), -Math.sin(close.yaw)]
  // From the dot back to the middle of the line.
  const half = (lines.at(-1)!.length / 2 - 0.5) * ADVANCE * em
  const rise = (lines.length - 1) * 0.5 * LEADING * em
  const s = (t: number, a: number, b: number) => ease.inOut(seg(t, a, b))

  // How high above the plate, as a power: then the dot grows evenly.
  const [far, near] = [Math.log(68), Math.log(0.9)]
  const span = THROUGH - CLOSE
  const power = (t: number) => {
    // From rest to a speed it keeps after 0.6 of the way.
    const x = clamp((t - CLOSE) / span)
    const r = clamp(x / 0.6)
    const way = 0.6 * (r ** 6 - 3 * r ** 5 + 2.5 * r ** 4) + Math.max(x - 0.6, 0)
    return { at: far + ((near - far) * way) / 0.7, speed: ((near - far) * ease.inOut(r)) / 0.7 / span }
  }
  const last = power(THROUGH)
  const drop = quintic(
    [PLATE.y + Math.exp(last.at), Math.exp(last.at) * last.speed, Math.exp(last.at) * last.speed ** 2],
    [end[1], 0, 0],
    LEVEL - THROUGH,
  )
  const high = (t: number) => (t < THROUGH ? PLATE.y + Math.exp(power(t).at) : drop(Math.min(t, LEVEL) - THROUGH))
  // Nothing but down until it is through.
  const free = THROUGH + 0.06
  const forward = (t: number) => -19 * (1 - s(t, free, LEVEL))
  const dot: [number, number] = [end[0] - way[0] * 19, end[2] - way[1] * 19]
  // It leans towards the end of the line from the first frame on.
  const lean = (t: number) => 1 - ease.inOut(clamp(lerp(0.12, 1, t / 1.55)))
  const fall = (t: number): Shot => {
    const f = forward(t)
    const l = lean(t)
    // Up on the plate is the way the camera flies.
    const from: V3 = [
      end[0] + way[0] * f - along[0] * half * l + way[0] * (rise - DOT.up * em) * l,
      high(t),
      end[2] + way[1] * f - along[1] * half * l + way[1] * (rise - DOT.up * em) * l,
    ]
    const level = s(t, free, 2.82)
    const pitch = lerp(Math.PI / 2, close.pitch, level)
    const out: V3 = [Math.sin(close.yaw) * Math.cos(pitch), Math.sin(pitch), Math.cos(close.yaw) * Math.cos(pitch)]
    const dist = lerp(from[1] / Math.sin(pitch), close.dist, s(t, 2.1, LEVEL))
    const open = Math.sin(Math.PI * seg(t, 1.5, 2.8)) ** 2
    return {
      at: [from[0] - out[0] * dist, from[1] - out[1] * dist, from[2] - out[2] * dist],
      yaw: close.yaw,
      pitch,
      dist,
      fov: lerp(30, close.fov, s(t, 1.9, LEVEL)) + open * 12,
      shift: [close.shift[0] * level, close.shift[1] * level],
      lens: close.lens * seg(t, 2.45, LEVEL),
      focus: close.focus,
    }
  }
  return { lines, em, fall, path: shotPath(keys), dot, yaw: close.yaw }
}

/** The smoothest way from one place, speed and push to another in time `T`. */
function quintic([p0, v0, a0]: V3, [p1, v1, a1]: V3, T: number): (t: number) => number {
  const [d, v, w] = [p1 - p0 - v0 * T - (a0 * T * T) / 2, v1 - v0 - a0 * T, a1 - a0]
  const c3 = (10 * d) / T ** 3 - (4 * v) / T ** 2 + w / (2 * T)
  const c4 = (-15 * d) / T ** 4 + (7 * v) / T ** 3 - w / T ** 2
  const c5 = (6 * d) / T ** 5 - (3 * v) / T ** 4 + w / (2 * T ** 3)
  return (t) => p0 + v0 * t + (a0 * t * t) / 2 + c3 * t ** 3 + c4 * t ** 4 + c5 * t ** 5
}

const scripts: Partial<Record<Cut, Script>> = {}

export function filmState(t: number, cut: Cut): FilmState {
  const page = landing(CUTS[cut].aspect)
  if (t >= FILM.join) return page
  const s = (scripts[cut] ??= script(cut))
  const layout = layoutOf(cut)
  const falling = t < LEVEL
  const shot = falling ? s.fall(t) : s.path(t)

  // The ripple leaves from where the thread came down.
  const wave = seg(t, 6.42, 9.3)
  const reach = wave ** 1.55 * 78
  const night = 1 - ease.inOut(seg(t, 6.7, 8.7))
  const over = wave >= 1

  const cells = STORY.values.map((v, i): CellFace => {
    const rise = ease.out(seg(t, 2.36 + i * 0.1, 2.95 + i * 0.1))
    const turned = ease.inOut(seg(t, WRITES[i]!, WRITES[i]! + 0.4))
    const written = t >= WRITES[i]! + 0.4
    // It brightens as it is written and settles.
    const flash = Math.exp(-(((t - WRITES[i]! - 0.3) / 0.16) ** 2)) * 0.5
    return { rise, up: written ? v : undefined, under: written ? undefined : v, turned: written ? 0 : turned, glow: 0.5 + 0.5 * turned + flash }
  }) as [CellFace, CellFace, CellFace]

  const m = memory({
    layout,
    cells,
    p: { rise: ease.out(seg(t, 4.2, 4.85)), thread: ease.inOut(seg(t, 4.78, FILM.landed)) },
    night,
    field: mix3(FACES[FACE.ink]!, FACES[FACE.pink]!, 1 - night),
  })
  // The cell takes the weight of the arrow.
  const since = t - FILM.landed + 0.03
  if (since > 0) m.tiles[0]!.at[1] -= Math.sin(since * 21) * Math.exp(-since * 9) * 0.075
  if (since > 0) m.threads[0]!.curve[3] = [...m.threads[0]!.curve[3]] as V3
  const thread = m.threads[0]
  if (thread && since > 0) thread.curve[3][1] = m.tiles[0]!.at[1] + 0.33

  const state: FilmState = {
    shot,
    mood: mixMood(dark, pink, 1 - night),
    face: over ? FACE.pink : FACE.ink,
    waves: wave > 0 && !over ? [{ x: page.threads[0]!.curve[3][0], z: page.threads[0]!.curve[3][2], reach, width: 5.5, to: FACE.pink, lift: 1.05, soft: 9, rough: 0.9 }] : [],
    bumps: [],
    ...m,
    lit: litBy(layout),
  }
  if (falling) {
    const from = eye(shot)
    state.near = 0.03
    // The letters are black until the camera gets close enough to see through.
    const seen = ease.inOut(seg(t, 1.0, 1.7))
    // From above there is little to catch the light: help it until it levels out.
    const above = 1 + 5 * (1 - ease.inOut(seg(t, 2.0, LEVEL)))
    state.mood = {
      ...state.mood,
      vignette: dark.vignette * seg(t, THROUGH, 2.5),
      skyLow: scale(dark.skyLow, seen),
      domeLow: scale(dark.domeLow, seen),
      domeHigh: scale(dark.domeHigh, seen * above),
      keyColor: scale(dark.keyColor, seen),
    }
    if (from[1] > PLATE.y) {
      const last = s.lines.at(-1)!.length
      const typed = t < FILM.typed ? last - 1 : last
      state.plate = {
        y: PLATE.y,
        deep: lerp(PLATE.thin, PLATE.deep, ease.inOut(seg(t, 0.95, 1.5))),
        dot: s.dot,
        yaw: s.yaw,
        em: s.em,
        lines: s.lines,
        typed,
        caret: t < FILM.typed || (t < 1.15 && t > FILM.typed) ? 1 : 0,
      }
    }
  }
  return state
}

/** The tip of the thread, for the sound to follow. */
export const tipAt = (t: number, cut: Cut): V3 | null => {
  const th = filmState(t, cut).threads[0]
  return th ? bezier(th.curve, th.to) : null
}
