/** Beat 10: every call that fib(4) makes, as one tree. */

import { type V3, clamp, lerp, mix3 } from '../../gl/math'
import { type Shot, frameShot } from '../camera'
import { INK, PALE, PORCELAIN, RAISED, TYPE, YELLOW, leap, piece, thread } from '../cast'
import { ease, seg } from '../clock'
import type { Cut } from '../landing'
import type { Part } from '../part'
import { TOP } from '../state'

/** As recorded, in the order they were made; `tests/story.test.ts` compares
 * them with the recording. */
export const CALLS = [
  { n: 4, parent: -1, enter: 2, exit: 54, gives: 3 },
  { n: 3, parent: 0, enter: 5, exit: 33, gives: 2 },
  { n: 2, parent: 1, enter: 8, exit: 24, gives: 1 },
  { n: 1, parent: 2, enter: 11, exit: 15, gives: 1 },
  { n: 0, parent: 2, enter: 17, exit: 21, gives: 0 },
  { n: 1, parent: 1, enter: 26, exit: 30, gives: 1 },
  { n: 2, parent: 0, enter: 35, exit: 51, gives: 1 },
  { n: 1, parent: 6, enter: 38, exit: 42, gives: 1 },
  { n: 0, parent: 6, enter: 44, exit: 48, gives: 0 },
] as const

/** The far left corner of the tree. */
export const CALLS_AT: [number, number] = [34, -74]
/** The middle of each call's far edge, from there: a tree, or on a tall screen
 * a list in the order they were made, each further in than its caller. */
const PLACES: Record<Cut, readonly (readonly [number, number])[]> = {
  wide: [[10, 0], [5, 4], [2, 8], [0, 12], [4, 12], [8, 8], [15, 4], [13, 8], [17, 8]],
  tall: [[1, 0], [2, 2], [3, 4], [4, 6], [4, 8], [3, 10], [2, 12], [3, 14], [3, 16]],
}

const soft = (t: number): number => t * t * (3 - 2 * t)
/** Where in the recording it is: it stops at the beat, then runs to the end. */
const clock = (u: number): number => 1 + 39 * soft(seg(u, 9.58, 9.92)) + 19 * soft(seg(u, 10.1, 10.42))
export const stepAt = (u: number): number => Math.min(58, Math.floor(clock(u)))

export function calls(u: number, cut: Cut, field: V3): Part {
  const at = clock(u)
  const begun = (n: number) => seg(at, CALLS[n]!.enter - 0.5, CALLS[n]!.enter + 1.5)
  const over = (n: number) => seg(at, CALLS[n]!.exit + 0.5, CALLS[n]!.exit + 4)
  const deep = cut === 'wide' ? 2 : 1
  const turned = CALLS.map((_, n) => ease.inOut(over(n)))
  const middle = (n: number): [number, number] => [CALLS_AT[0] + PLACES[cut][n]![0], CALLS_AT[1] + PLACES[cut][n]![1]]

  const tiles = CALLS.flatMap((c, n) => {
    const rise = ease.out(seg(at, c.enter - 0.5, c.enter + 2.5))
    if (rise <= 0) return []
    // The one that runs is the one that waits for no other.
    const waits = Math.max(0, ...CALLS.map((d, m) => (d.parent === n ? begun(m) * (1 - clamp(over(m) * 2)) : 0)))
    const dark = seg(turned[n]!, 0.35, 0.6)
    const [x, z] = middle(n)
    const label = `fib(${c.n})`
    return piece(x - 1, z, {
      field, rise, wide: 3, deep,
      color: mix3(mix3(PORCELAIN, YELLOW, begun(n) * (1 - waits)), INK, dark),
      ink: mix3(TYPE, PALE, dark),
      underneath: turned[n]! > 0 ? INK : undefined,
      turned: turned[n],
      up: label, em: 0.7,
      under: String(c.gives), underEm: 0.86,
      front: turned[n]! > 0.5 ? label : undefined, frontEm: 0.32,
    })
  })

  const threads = CALLS.flatMap((c, n) => {
    const to = ease.inOut(seg(at, c.enter - 1.5, c.enter + 1.5))
    if (c.parent < 0 || to <= 0) return []
    const [[px, pz], [x, z]] = [middle(c.parent), middle(n)]
    const high = (m: number) => RAISED + TOP + leap(turned[m]!) * (0.75 + 0.55 * deep)
    if (cut === 'tall') {
      // Out to the left and back in, clear of the names.
      const [a, b]: V3[] = [[px - 1.36, high(c.parent) - 0.02, pz + 0.1], [x - 1.32, high(n), z - 0.05]]
      const out = 0.7 + 0.05 * (z - pz)
      return { ...thread(a, b, { to, thick: 0.045 }), curve: [a, [a[0] - out, a[1] + 0.7, a[2] + 0.2], [b[0] - out - 0.5, b[1] + 0.7, b[2] - 0.5], b] as [V3, V3, V3, V3] }
    }
    // Beside the writing on the caller, down on the rim of the call.
    const side = Math.sign(x - px)
    const [a, b]: V3[] = [[px + side * 1.2, high(c.parent) - 0.02, pz + 1.2], [x - side * 0.6, high(n), z - 0.3]]
    return thread(a, b, { to, thick: 0.055, height: lerp(0.5, 1.3, seg(Math.abs(x - px), 1, 6)) })
  })
  const [w, d] = cut === 'wide' ? [17, 13] : [5, 16]
  return { tiles, threads, calm: [[CALLS_AT[0] + w / 2, CALLS_AT[1] + d / 2, (Math.max(w, d) / 2 + 2) / 0.6]] }
}

export function callsShot(cut: Cut, aspect: number): Shot {
  const [x, z] = CALLS_AT
  return cut === 'wide'
    ? frameShot({ box: [[x - 1.6, 0, z - 0.6], [x + 18.6, 1, z + 13.6]], rect: [0.05, 0.4, 0.96, 0.97], yaw: -0.16, pitch: 0.54, fov: 28, lens: 0.05 }, aspect)
    : frameShot({ box: [[x - 1.4, 0, z - 0.6], [x + 5.4, 1, z + 16.6]], rect: [0.04, 0.4, 0.96, 0.97], yaw: 0.1, pitch: 0.56, fov: 30, lens: 0.05 }, aspect)
}
