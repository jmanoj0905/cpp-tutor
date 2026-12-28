/** Beat 11: a table filled in, every entry as high as its value. */

import { type V3, mix3 } from '../../gl/math'
import { type Shot, frameShot } from '../camera'
import { INK, PALE, PORCELAIN, TYPE, YELLOW, piece } from '../cast'
import { ease, seg } from '../clock'
import type { Cut } from '../landing'
import type { Part } from '../part'
import { FACE, FACES, TOP, type TileSpec } from '../state'

const [FROM, TO] = ['horse', 'ros']
/** As recorded: how many edits turn the first letters of one word into the
 * first letters of the other. `tests/story.test.ts` compares it. */
export const VALUES = [
  [0, 1, 2, 3],
  [1, 1, 2, 3],
  [2, 2, 1, 2],
  [3, 2, 2, 2],
  [4, 3, 3, 2],
  [5, 4, 4, 3],
] as const

/** The entries in the order the program fills them in. */
export const ORDER: [number, number][] = [
  ...[1, 2, 3, 4, 5].map((i): [number, number] => [i, 0]),
  ...[1, 2, 3].map((j): [number, number] => [0, j]),
  ...[1, 2, 3, 4, 5].flatMap((i) => [1, 2, 3].map((j): [number, number] => [i, j])),
]
/** What an entry is worked out from. */
export const sources = (i: number, j: number): [number, number][] =>
  !i || !j ? [] : FROM[i - 1] === TO[j - 1] ? [[i - 1, j - 1]] : [[i - 1, j], [i, j - 1], [i - 1, j - 1]]

/** Where entry 0,0 stands. */
export const TABLE_AT: [number, number] = [44, -104]
const STEP = 0.38
const BLUE = FACES[FACE.blue]!

export function table(u: number, field: V3): Part {
  const [x, z] = TABLE_AT
  const done = ORDER.length * seg(u, 10.62, 10.97)
  const there = ease.out(seg(u, 10.5, 10.62))
  // The entry being worked out is yellow until the next one is.
  const lit = ORDER.map((_, n) => seg(done, n, n + 0.5) * (1 - seg(done, n + 1, n + 1.5)))
  const tiles: TileSpec[] = []
  if (there <= 0) return { tiles, threads: [], calm: [] }

  VALUES.forEach((row, i) =>
    row.forEach((value, j) => {
      const n = ORDER.findIndex((o) => o[0] === i && o[1] === j)
      const written = n < 0 ? 1 : seg(done, n, n + 0.7)
      const used = Math.max(0, ...ORDER.map((o, m) => (sources(...o).some((s) => s[0] === i && s[1] === j) ? lit[m]! : 0)))
      const color = mix3(mix3(PORCELAIN, BLUE, used), YELLOW, n < 0 ? 0 : lit[n]!)
      const t = piece(x + j, z + i, { field, rise: there, color, ink: mix3(TYPE, [1, 1, 1], used), up: String(value), em: 0.5 })
      // Not worked out yet: there, but faint.
      t.ink = mix3(color, t.ink!, 0.25 + 0.75 * written)
      t.up = t.down = mix3(field, color, there * (0.55 + 0.45 * written))
      if (written < 0.4) t.top = { text: '0', em: 0.5 }
      const lift = 0.14 * there + value * STEP * ease.inOut(written)
      t.at[1] = lift / 2
      t.half![1] = TOP + lift / 2
      tiles.push(t)
    }),
  )
  const letter = (i: number, k: number, up: string) => {
    const t = piece(i, k, { field, rise: there, color: INK, ink: PALE, up, em: 0.5 })
    t.at[1] = 0.04 * there
    tiles.push(t)
  }
  // On the sides that face the camera: behind the table they could not be
  // seen. The first entries are for no letters at all.
  ;['""', ...FROM].forEach((c, i) => letter(x + 4, z + i, c))
  ;['""', ...TO].forEach((c, j) => letter(x + j, z + 6, c))
  return { tiles, threads: [], calm: [[x + 2, z + 3, 9]] }
}

export function tableShot(cut: Cut, aspect: number): Shot {
  const [x, z] = TABLE_AT
  const box: [V3, V3] = [[x - 0.5, 0, z - 0.5], [x + 4.5, 1.7, z + 6.5]]
  return cut === 'wide'
    ? frameShot({ box, rect: [0.42, 0.3, 0.97, 0.97], yaw: 0.56, pitch: 0.74, fov: 27, lens: 0.05 }, aspect)
    : frameShot({ box, rect: [0.05, 0.4, 0.95, 0.94], yaw: 0.5, pitch: 0.76, fov: 30, lens: 0.05 }, aspect)
}
