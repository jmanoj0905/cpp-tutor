/** When things happen in the film. Nothing here needs the 3D world, so the page
 * can play the film before that has loaded. */

export const FILM = {
  seconds: 10.5,
  fps: 60,
  /** From here on nothing moves: the page takes over. */
  join: 10,
  typed: 0.65,
  landed: 6.1,
  /** The page's own words come in. */
  words: 8.7,
} as const

export interface Caption {
  from: number
  /** Lines that go at the same time are up side by side. */
  to: number
  /** A line of programs/story.cpp. */
  code: string
}
export const captions: Caption[] = [
  { from: 2.3, to: 2.94, code: 'int* p = new int[3];' },
  { from: 2.94, to: 4.6, code: 'p[0] = 10;' },
  { from: 3.36, to: 4.6, code: 'p[1] = 20;' },
  { from: 3.78, to: 4.6, code: 'p[2] = 30;' },
]
