/** Hears what happens between two pictures of the world. The film and the page
 * are drawn from the same states, so they sound alike and never out of step. */

import { type V3, clamp, dot, rotate, sub } from '../gl/math'
import { eye, project } from '../world/camera'
import { RAISED } from '../world/cast'
import { TOP, type ThreadSpec, type TileSpec, type WorldState } from '../world/state'

/** `pan`: -1 is left, 1 is right. */
export type Heard =
  /** A tile that was turning comes to rest. `size` in field tiles. */
  | { kind: 'tile'; pan: number; size: number }
  /** A tile shows something else than before. */
  | { kind: 'says'; pan: number; text: string }
  /** A thread comes down on its end. */
  | { kind: 'lands'; pan: number }
  /** A front crosses the field, over this many rows, this far from the middle of the picture. */
  | { kind: 'wave'; many: number; far: number }
  /** The window goes over. */
  | { kind: 'window'; pan: number }

const angle = (t: TileSpec): number => (typeof t.turn === 'object' ? 2 * Math.acos(Math.min(1, Math.abs(t.turn[3]))) : (t.turn ?? 0))
/** What can be read on it now. */
const shown = (t: TileSpec): string | undefined => {
  const over = typeof t.turn === 'object' ? 0 : Math.round(Math.abs(t.turn ?? 0) / Math.PI) % 2
  return (over ? t.bottom : t.top)?.text
}
const REST = RAISED + TOP
/** A thread is there, and its end is down. */
const down = (t: ThreadSpec): boolean => t.to >= 0.998 && t.curve[3][1] < REST + 0.06

/** Where thing `i` was in the last picture. Scenes come and go at either end
 * of the list, so it kept its number or moved with all the others. */
function matching<T>(was: readonly T[], now: readonly T[], i: number, at: (t: T) => V3): number {
  const [x, , z] = at(now[i]!)
  return [i, i + was.length - now.length].find((j) => was[j] && Math.abs(at(was[j]!)[0] - x) + Math.abs(at(was[j]!)[2] - z) < 0.8) ?? -1
}

/** More tiles than this that speak, or lie down, at one moment are one sound. */
const VOICES = 5
const TILES = 12
/** Further than this between two pictures is a cut. */
const CUT = 12

export class Ear {
  private before: WorldState | null = null
  /** Which tiles were turning. */
  private busy: boolean[] = []

  /** Takes the next picture. `moved`: how far the camera went, seen from what it looks at. */
  hear(now: WorldState): { heard: Heard[]; moved: number } {
    const was = this.before
    this.before = now
    const nothing = { heard: [], moved: 0 }
    if (!was) return nothing
    const [from, to] = [eye(was.shot), eye(now.shot)]
    const far = Math.hypot(...sub(to, from))
    if (far > CUT || Math.hypot(...sub(now.shot.at, was.shot.at)) > CUT) {
      this.busy = []
      return nothing
    }
    const pan = (p: V3) => clamp(project(now.shot, 1.6, p)[0], -1, 1)
    const heard: Heard[] = []
    const few = (all: Heard[], most: number, size: number) => heard.push(...(all.length > most ? [{ kind: 'tile', pan: 0, size } as const] : all))

    const says: Heard[] = []
    const rests: Heard[] = []
    this.busy = now.tiles.map((t, i) => {
      const j = matching(was.tiles, now.tiles, i, (o) => o.at)
      const old = was.tiles[j]
      if (!old) return false
      const turned = Math.abs(angle(t) - angle(old)) > 1e-7
      if (!turned && this.busy[j]) rests.push({ kind: 'tile', pan: pan(t.at), size: t.half ? t.half[0] * t.half[2] * 4 : 1 })
      const text = shown(t)
      if (text && text !== shown(old)) says.push({ kind: 'says', pan: pan(t.at), text })
      return turned
    })
    few(rests, TILES, rests.length / 2)
    few(says, VOICES, says.length / 4)

    now.threads.forEach((t, i) => {
      const old = was.threads[matching(was.threads, now.threads, i, (o) => o.curve[0])]
      if (old && down(t) && !down(old)) heard.push({ kind: 'lands', pan: pan(t.curve[3]) })
    })

    now.waves.forEach((w, i) => {
      const old = was.waves[i]
      if (!old || old.x !== w.x || old.z !== w.z || old.reach === w.reach) return
      const away = Math.hypot(now.shot.at[0] - w.x, now.shot.at[2] - w.z)
      heard.push({ kind: 'wave', many: Math.abs(w.reach - old.reach), far: Math.abs(away - w.reach) })
    })

    if (was.slab && now.slab) {
      const side = (s: WorldState, e: V3) => dot(rotate(s.slab!.turn, [0, 0, 1]), sub(e, s.slab!.at)) > 0
      if (side(was, from) !== side(now, to)) heard.push({ kind: 'window', pan: pan(now.slab.at) })
    }
    return { heard, moved: far / Math.max(4, now.shot.dist) }
  }
}
