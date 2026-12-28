/** The page's world: what there is to see at each beat, and between them. */

import { type V3, clamp, lerp, mix3, scale } from '../gl/math'
import { RED } from './cast'
import { type Block, type Key, type Shot, clear, eye, ground, mixShot, shotPath } from './camera'
import { ease, seg } from './clock'
import { type Cut, MIST, cutFor, landingVeil, layoutOf, litBy } from './landing'
import { type Mood, dark, mixMood, pink, white } from './moods'
import { type Part, together } from './part'
import { CALLS_AT, calls, callsShot } from './scenes/calls'
import { grin, grinLit, grinShot } from './scenes/grin'
import { LIST_AT, list, listShots } from './scenes/list'
import { MAKER_AT, filmed, made, madeLit, madeShots, maker } from './scenes/made'
import { lostAt, pointerShots, pointers } from './scenes/pointers'
import { TABLE_AT, table, tableShot } from './scenes/table'
import { type Panel, WINDOW_AT, appWindow, windowShots } from './scenes/window'
import { FACE, FACES, TOP, type Wave, type WorldState } from './state'

/** The blocks of words in index.html, in order. Beat `n` is at `n` on the clock. */
export const BEATS = [
  'landing', 'int', 'copy', 'move', 'write', 'free', 'error',
  'nodes', 'list', 'reverse', 'calls', 'table', 'window', 'try',
  'made', 'film', 'maker', 'download',
] as const
export type Beat = (typeof BEATS)[number]
export type { Block }

/** The visitor's pointer: where on the screen, -1 to 1, and how much it counts. */
export interface Touch {
  x: number
  y: number
  force: number
}

/** The field turns over, and with it the time of day. */
interface Turn {
  from: number
  to: number
  /** Where the front starts. */
  at: [number, number]
  face: number
  mood: Mood
}
const TURNS: Turn[] = [
  { from: 4.46, to: 4.98, at: [2, 2], face: FACE.ink, mood: dark },
  { from: 6.32, to: 6.92, at: LIST_AT, face: FACE.pink, mood: pink },
  { from: 11.4, to: 11.96, at: [TABLE_AT[0] + 3, TABLE_AT[1] + 5], face: FACE.white, mood: white },
  { from: 13.3, to: 13.94, at: [WINDOW_AT[0], WINDOW_AT[2] + 8], face: FACE.ink, mood: dark },
  { from: 16.32, to: 16.94, at: MAKER_AT, face: FACE.pink, mood: pink },
]

function day(u: number, shot: Shot): Pick<WorldState, 'face' | 'waves' | 'mood'> & { night: number; field: V3 } {
  let [face, mood]: [number, Mood] = [FACE.pink, pink]
  let field = FACES[face]!
  let night = 0
  const waves: Wave[] = []
  for (const t of TURNS) {
    const way = seg(u, t.from, t.to)
    if (way <= 0) break
    const light = ease.inOut(clamp((way - 0.06) / 0.72))
    mood = mixMood(mood, t.mood, light)
    field = mix3(field, FACES[t.face]!, light)
    night = lerp(night, t.mood === dark ? 1 : 0, light)
    if (way >= 1) {
      face = t.face
      continue
    }
    // Past everything the camera can see by the time it is done.
    const from = eye(shot)
    const far = Math.hypot(from[0] - t.at[0], from[2] - t.at[1]) + mood.fogFar * Math.max(1, shot.dist / 17) + 14
    waves.push({ x: t.at[0], z: t.at[1], reach: way ** 1.6 * far, width: 5.5, to: t.face, lift: 1.05, soft: 9, rough: 0.9 })
  }
  return { face, mood, waves, night, field }
}

const paths = new Map<number, { words: readonly Block[] | undefined; at: (u: number) => Shot }>()

/** The camera stops at each beat, and is never quite still there. */
function path(aspect: number, words?: readonly Block[]): (u: number) => Shot {
  const known = paths.get(aspect)
  if (known && known.words === words) return known.at
  const cut = cutFor(aspect)
  const shots = [
    ...pointerShots(cut, aspect),
    ...listShots(cut, aspect),
    callsShot(cut, aspect),
    tableShot(cut, aspect),
    ...windowShots(cut, aspect),
    ...madeShots(cut, aspect),
    grinShot(cut, aspect),
  ].map((shot, i) => (words?.[i] ? clear(shot, words[i]) : shot))
  const keys: Key[] = [{ u: 0.06, shot: shots[0]! }]
  shots.forEach((shot, i) => {
    if (i) keys.push({ u: i - 0.16, shot }, { u: i + 0.24, shot: { ...shot, dist: shot.dist * 0.965, yaw: shot.yaw + 0.025 } })
  })
  // From one place to the next it flies high.
  const [a, b] = [shots[6]!, shots[7]!]
  keys.push({ u: 6.52, shot: { ...mixShot(a, b, 0.5), dist: 46, pitch: 0.62, shift: [0, 0], lens: 0 } })
  keys.sort((p, q) => p.u - q.u)
  const p = shotPath(keys)
  if (paths.size > 8) paths.clear()
  paths.set(aspect, { words, at: p })
  return p
}

/** Where the words are when nobody has measured them. */
const SPACE: Record<Cut, Block> = { wide: [0.44, 0.48], tall: [0.94, 0.36] }

/** The air is thicker behind the words while they are up. */
function veil(u: number, aspect: number, words?: readonly Block[]): WorldState['veil'] {
  const i = Math.round(u)
  const up = seg(u, i - 0.46, i - 0.16) * (1 - seg(u, i + 0.3, i + 0.48))
  if (!i) {
    const [right, bottom, thick] = landingVeil(aspect)
    return [right, bottom, thick * ease.inOut(1 - seg(u, 0.3, 0.48))]
  }
  return [...(words?.[i] ?? SPACE[cutFor(aspect)]), MIST * ease.inOut(up)]
}

/** What the shadows cover follows what the camera looks at. */
function lit(u: number, cut: Cut): WorldState['lit'] {
  const wide = cut === 'wide'
  const [[lx, lz], [cx, cz], [tx, tz]] = [LIST_AT, CALLS_AT, TABLE_AT]
  const stops: [number, WorldState['lit']][] = [
    [6.3, litBy(layoutOf(cut))],
    [6.7, { at: [lx + 12, 0, lz], size: 17 }],
    [7.7, { at: [lx + (wide ? 10 : 2), 0, lz + (wide ? 0 : 5)], size: wide ? 13 : 9 }],
    [9.4, { at: [lx + (wide ? 10 : 2), 0, lz + (wide ? 0 : 5)], size: wide ? 13 : 9 }],
    [9.7, { at: [cx + (wide ? 8.5 : 4), 0, cz + (wide ? 6 : 8)], size: 12 }],
    [10.45, { at: [cx + (wide ? 8.5 : 4), 0, cz + (wide ? 6 : 8)], size: 12 }],
    [10.75, { at: [tx + 1, 0, tz + 2], size: 7 }],
    [11.5, { at: [tx + 1, 0, tz + 2], size: 7 }],
    [11.8, { at: [WINDOW_AT[0], 0, WINDOW_AT[2]], size: 12 }],
    [13.4, { at: [WINDOW_AT[0], 0, WINDOW_AT[2]], size: 12 }],
    ...madeLit(cut).flatMap((l, i): [number, WorldState['lit']][] => [[13.65 + i, l], [14.4 + i, l]]),
    [16.62, grinLit()],
  ]
  let now = stops[0]!
  for (const s of stops.slice(1)) {
    if (u <= now[0]) break
    const t = ease.inOut(seg(u, now[0], s[0]))
    now = [s[0], { at: mix3(now[1].at, s[1].at, t), size: lerp(now[1].size, s[1].size, t) }]
  }
  return now[1]
}

/** `panel`: where on the screen the page's own player is. `words`: how much of
 * it the words of each beat take. */
export function worldAt(u: number, aspect: number, touch?: Touch, panel?: Panel, words?: readonly Block[]): WorldState {
  const cut = cutFor(aspect)
  let shot = path(aspect, words)(u)
  const { night, field, ...light } = day(u, shot)
  const parts: Part[] = []
  if (u < 6.9) parts.push(pointers(u, cut, field, night))
  if (u > 6.45 && u < 10.3) parts.push(list(u, cut, field))
  if (u > 9.5 && u < 10.9) parts.push(calls(u, cut, field))
  if (u > 10.4 && u < 11.9) parts.push(table(u, field))
  if (u > 13.5 && u < 14.75) parts.push(made(u, cut, field))
  if (u > 14.5 && u < 15.75) parts.push(filmed(u, cut, field))
  if (u > 15.5 && u < 16.75) parts.push(maker(u, cut, field))
  if (u > 16.3) parts.push(grin(u))
  const { bumps, ...things } = together(parts)
  // Red is for pointers to memory that is gone, and only while they are there.
  const lost = u < 7 ? lostAt(u) : 0
  if (lost > 0 && night > 0) light.mood = { ...light.mood, thread: mix3(light.mood.thread, scale(RED, 5), lost) }

  if (touch && touch.force > 0) {
    // The tiles rise to the pointer, and the camera leans a little its way.
    const at = ground(shot, aspect, touch.x, touch.y, TOP)
    if (at) bumps.push({ x: at[0], z: at[2], radius: 2.3, height: 0.24 * touch.force })
    shot = { ...shot, yaw: shot.yaw + touch.x * 0.016 * touch.force, pitch: shot.pitch - touch.y * 0.008 * touch.force }
  }
  if (cut === 'tall') {
    // On a phone the window goes up and away as the page is scrolled.
    const gone = 2.6 * seg(u, 12.3, 13) * (1 - ease.inOut(seg(u, 13.2, 13.8)))
    shot = { ...shot, shift: [shot.shift[0], shot.shift[1] + gone] }
  }
  // Clear enough to see the far end of the list. Where the camera looks down,
  // it closes behind the words, and around the player there is hardly a field.
  const row = seg(u, 6.5, 6.8) * (1 - seg(u, 7.5, 7.9))
  const down = (cut === 'tall' ? seg(u, 7.5, 7.9) : seg(u, 9.4, 9.8)) * (1 - seg(u, 11.3, 11.6))
  const paper = seg(u, 12.4, 12.75) * (1 - seg(u, 13.2, 13.5))
  const [near, far] = cut === 'tall' ? [0.05, 0.34] : [0.52, 0.47]
  const air: [number, number] = [
    lerp(1 + 0.4 * row + 0.1 * down, near, paper),
    lerp(1 + 0.4 * row - 0.37 * down, far, paper),
  ]
  return { shot, air, veil: veil(u, aspect, words), ...light, ...things, bumps, lit: lit(u, cut), slab: appWindow(u, shot, aspect, cut, panel) }
}
