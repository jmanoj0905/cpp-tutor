/** The picture the film ends on and the page begins with. */

import { type Shot, coverShot, frameShot } from './camera'
import { type Layout, TALL, WIDE, atRest, memory } from './memory'
import { pink } from './moods'
import { FACE, type WorldState } from './state'

/** The film is made in two shapes. Each fills the screen like `object-fit:
 * cover`, held at `place` (`object-position` in styles/page.css). `words`: how
 * far the page's words reach at its end. */
export const CUTS = {
  wide: { aspect: 16 / 9, place: [0.55, 0.88], words: [0.58, 0.57] },
  tall: { aspect: 9 / 16, place: [0.5, 0.85], words: [0.94, 0.44] },
} as const

/** How much thicker the air is behind words. */
export const MIST = 0.55

export type Cut = keyof typeof CUTS
/** The same rule as the media query in styles/page.css. */
export const cutFor = (aspect: number): Cut => (aspect <= 1.099 ? 'tall' : 'wide')
export const layoutOf = (cut: Cut): Layout => (cut === 'tall' ? TALL : WIDE)

/** As the film ends. */
export function landingShot(cut: Cut): Shot {
  return cut === 'wide'
    ? frameShot(
        { box: [[-5.4, 0, 0.5], [3.5, 2.4, 2.5]], rect: [0.08, 0.44, 0.94, 0.93], yaw: 0.26, pitch: 0.41, fov: 26, lens: 0.07, focus: -0.86 },
        CUTS.wide.aspect,
      )
    : frameShot(
        { box: [[0.5, 0, -2.5], [3.5, 2.2, 2.5]], rect: [0.07, 0.46, 0.93, 0.94], yaw: 0.16, pitch: 0.47, fov: 28, lens: 0.06, focus: -1.4 },
        CUTS.tall.aspect,
      )
}

/** As it is on a screen of this shape. */
export function landingAt(aspect: number): Shot {
  const cut = cutFor(aspect)
  return coverShot(landingShot(cut), CUTS[cut].aspect, aspect, CUTS[cut].place)
}

/** What is `words` in the film is there on a screen of this shape. */
export function landingVeil(aspect: number): [number, number, number] {
  const { aspect: film, place: [ox, oy], words: [right, bottom] } = CUTS[cutFor(aspect)]
  const [across, down] = [Math.min(1, aspect / film), Math.min(1, film / aspect)]
  return [(right - (1 - across) * ox) / across, (bottom - (1 - down) * oy) / down, MIST]
}

export function landing(aspect: number): WorldState {
  const layout = layoutOf(cutFor(aspect))
  return {
    shot: landingAt(aspect),
    veil: landingVeil(aspect),
    mood: pink,
    face: FACE.pink,
    waves: [],
    bumps: [],
    ...memory(atRest(layout)),
    lit: litBy(layout),
  }
}

/** What the shadows cover while the story's memory is in view. */
export const litBy = (l: Layout): WorldState['lit'] => ({
  at: [(l.p[0] + l.cells[0]) / 2 + 1, 0, (l.p[1] + l.cells[1]) / 2],
  size: 8.5,
})
