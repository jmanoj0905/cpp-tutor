/** Beats 1 to 6: an int, a pointer to it, and what goes wrong. */

import type { V3 } from '../../gl/math'
import { type Framing, type Shot, frameShot } from '../camera'
import { ease, seg } from '../clock'
import { type Cut, landingAt, layoutOf } from '../landing'
import { STORY, memory } from '../memory'
import type { Part } from '../part'

/** How far the block is gone: 1 from the end of `delete[]` on. */
export const lostAt = (u: number): number => seg(u, 4.56, 4.86)

export function pointers(u: number, cut: Cut, field: V3, night: number): Part {
  return memory({
    layout: layoutOf(cut),
    cells: [
      { rise: 1, up: STORY.values[0], under: STORY.bytes, underEm: 0.128, turned: ease.inOut(seg(u, 0.52, 0.86)) + ease.inOut(seg(u, 1.3, 1.62)) },
      { rise: 1, up: STORY.values[1] },
      { rise: 1, up: STORY.values[2], under: STORY.last, mark: 1, turned: ease.inOut(seg(u, 3.42, 3.8)) },
    ],
    // One int, and nothing that points at it, for the length of a beat.
    p: {
      rise: 1 - ease.inOut(seg(u, 0.38, 0.68)) + ease.out(seg(u, 1.24, 1.54)),
      thread: 1 - ease.inOut(seg(u, 0.16, 0.5)) + ease.inOut(seg(u, 1.38, 1.76)),
      bright: 1 - 0.75 * seg(u, 5.4, 5.8),
    },
    best: { rise: ease.out(seg(u, 1.36, 1.7)), thread: ease.inOut(seg(u, 1.6, 1.92)), at: seg(u, 2.4, 2.66) + seg(u, 2.68, 2.94) },
    night,
    field,
    lost: lostAt(u),
    low: ease.inOut(seg(u, 2.2, 3.7)) * (1 - ease.inOut(seg(u, 4.3, 4.8))) + ease.inOut(seg(u, 5.35, 5.8)),
  })
}

/** What each beat looks at, on a wide screen and on a tall one. */
export function pointerShots(cut: Cut, aspect: number): Shot[] {
  const { cells: [cx, cz], p, best } = layoutOf(cut)
  const wide = cut === 'wide'
  const shoot = (f: Framing) => frameShot(f, aspect)
  const one = (n: number, high = 1.0): [V3, V3] => [[cx + n - 0.5, 0, cz - 0.5], [cx + n + 0.5, high, cz + 0.5]]
  const all: [V3, V3] = [[Math.min(p[0], cx) - 0.6, 0, Math.min(p[1], cz) - 0.6], [Math.max(best[0] + 1, cx + 2) + 0.6, 2.4, Math.max(p[1], cz) + 0.6]]
  return wide
    ? [
        landingAt(aspect),
        shoot({ box: one(0), rect: [0.5, 0.46, 0.78, 0.92], yaw: 0.14, pitch: 0.5, fov: 27, lens: 0.13 }),
        shoot({ box: all, rect: [0.09, 0.42, 0.95, 0.94], yaw: -0.3, pitch: 0.36, fov: 28, lens: 0.06 }),
        shoot({ box: all, rect: [0.03, 0.46, 0.96, 0.98], yaw: -0.08, pitch: 0.36, fov: 28, lens: 0.07 }),
        // The threads come in from the left.
        shoot({ box: one(2, 1.1), rect: [0.62, 0.45, 0.88, 0.88], keep: [0, 0.4, 0.88, 0.9], yaw: -0.34, pitch: 0.42, fov: 27, lens: 0.12 }),
        shoot({ box: all, rect: [0.1, 0.42, 0.95, 0.92], yaw: 0.36, pitch: 0.44, fov: 28, lens: 0.06 }),
        // As close as it gets with the pointer whole that is read through.
        shoot({ box: [[best[0] - 0.5, 0, best[1] - 0.6], [cx + 2.6, 1.3, cz + 0.6]], rect: [0.01, 0.46, 0.9, 1.03], keep: [0, 0.57, 0.97, 0.96], yaw: -0.36, pitch: 0.46, fov: 28, lens: 0.1 }),
      ]
    : [
        landingAt(aspect),
        shoot({ box: one(0), rect: [0.3, 0.55, 0.84, 0.88], yaw: 0.14, pitch: 0.5, fov: 30, lens: 0.12 }),
        shoot({ box: [[cx - 0.6, 0, p[1] - 0.5], [best[0] + 1.6, 1.6, cz + 0.6]], rect: [0.05, 0.46, 0.96, 0.92], yaw: -0.16, pitch: 0.52, fov: 30, lens: 0.05 }),
        shoot({ box: [[cx - 0.6, 0, p[1] - 0.5], [best[0] + 1.6, 1.6, cz + 0.6]], rect: [0.05, 0.46, 0.96, 0.92], yaw: 0.06, pitch: 0.48, fov: 30, lens: 0.05 }),
        shoot({ box: one(2, 1.1), rect: [0.34, 0.6, 0.84, 0.9], yaw: -0.2, pitch: 0.4, fov: 30, lens: 0.1 }),
        shoot({ box: [[cx - 0.6, 0, p[1] - 0.5], [best[0] + 1.6, 1.6, cz + 0.6]], rect: [0.05, 0.46, 0.96, 0.9], yaw: 0.2, pitch: 0.54, fov: 30, lens: 0.05 }),
        shoot({ box: [[cx + 0.8, -0.4, p[1] - 0.5], [best[0] + 1.6, 1, cz + 0.6]], rect: [0.05, 0.6, 0.95, 0.96], yaw: -0.05, pitch: 0.5, fov: 30, lens: 0.07 }),
      ]
}
