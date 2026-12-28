/** Beats 12 and 13: the app's window. It comes out of the mist, turns over to
 * show more, and ends where the page has one of its own. */

import { type Quat, type V3, aboutX, add, between, compose, lerp, mix3, scale, towards } from '../../gl/math'
import { type Shot, basis, eye, frameShot, halfHeight } from '../camera'
import { ease, seg } from '../clock'
import type { Cut } from '../landing'
import type { SlabSpec } from '../state'

/** Pictures of the app, in src/assets/shots, in the order they are shown. */
export const PICTURES = ['story', 'list', 'calls', 'story'] as const
export type Picture = (typeof PICTURES)[number]

/** A part of the screen: left, top, right, bottom, 0 to 1 from the upper left. */
export type Panel = readonly [number, number, number, number]
/** Where the page's player is when nobody says. */
const PANEL: Panel = [0.09, 0.2, 0.91, 0.95]

/** From here on the page's own player covers the window. */
export const HANDED_OVER = 12.84

/** The middle of the window, and half its size: 1200 by 684 points. */
export const WINDOW_AT: V3 = [46, 5.3, -148]
const HALF: V3 = [7, 3.99, 0.11]
/** How far from the camera it ends: closer than the field anywhere in view. */
const CLOSE = 20
const TURNS = [[12.1, 12.21], [12.27, 12.38], [12.46, 12.66]] as const

export function appWindow(u: number, shot: Shot, aspect: number, cut: Cut, panel: Panel = PANEL): SlabSpec | undefined {
  if (u < 11.5 || u >= 13) return undefined
  const turned = TURNS.reduce((sum, [a, b]) => sum + ease.inOut(seg(u, a, b)), 0)
  const side = Math.min(PICTURES.length - 2, Math.floor(turned))
  // It stands up as it comes nearer.
  const up = ease.out(seg(u, 11.6, 12))
  let at: V3 = [WINDOW_AT[0], WINDOW_AT[1] - 2.4 * (1 - up), WINDOW_AT[2]]
  let stand = aboutX(-lerp(1.2, 0.04, up))
  let half = HALF
  if (cut === 'wide') {
    // Flat to the camera, where the player is and as large.
    const near = ease.inOut(seg(u, 12.42, HANDED_OVER))
    const { right, up: high, back } = basis(shot)
    const [h, w] = [halfHeight(shot.fov) * CLOSE, halfHeight(shot.fov) * aspect * CLOSE]
    const [l, t, r, b] = panel
    const there = add(
      add(eye(shot), scale(back, -CLOSE - HALF[2])),
      add(scale(right, (l + r - 1 - shot.shift[0]) * w), scale(high, (1 - t - b - shot.shift[1]) * h)),
    )
    at = mix3(at, there, near)
    stand = between(stand, towards(right, high, back), near)
    half = mix3(HALF, [(r - l) * w, (b - t) * h, HALF[2]], near)
  }
  return {
    at,
    turn: compose(stand, aboutX(-Math.PI * turned)) as Quat,
    half,
    // Two pictures at a time: the one that goes and the one that comes.
    front: PICTURES[side % 2 ? side + 1 : side]!,
    back: PICTURES[side % 2 ? side : side + 1]!,
  }
}

export function windowShots(cut: Cut, aspect: number): Shot[] {
  const [x, y, z] = WINDOW_AT
  const box: [V3, V3] = [[x - HALF[0], y - HALF[1], z - 0.2], [x + HALF[0], y + HALF[1], z + 0.2]]
  const down = { at: [x, 0, z] as V3, yaw: 0, pitch: 0.52, dist: 40, fov: 28, shift: [0, 0] as [number, number], lens: 0, focus: 0 }
  return cut === 'wide'
    ? [frameShot({ box, rect: [0.335, 0.28, 0.975, 0.95], yaw: 0.42, pitch: 0.13, fov: 28, lens: 0.03 }, aspect), down]
    : [frameShot({ box, rect: [0.05, 0.42, 0.97, 0.86], yaw: 0.36, pitch: 0.14, fov: 30, lens: 0.03 }, aspect), down]
}
