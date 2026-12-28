/** How the page opens: with the film, and then without a seam as itself. */

export interface Boot {
  phase: 'film' | 'page'
  /** The live 3D world: on its way, there, or not to be had. */
  world: 'coming' | 'ready' | 'none'
  /** The film ran to its end, so its last picture is the landing. */
  over: boolean
  /** How far the film is, and for how many seconds it has not moved. */
  at: number
  waited: number
}

export type Signal =
  /** Time passes while the film is at `at`. */
  | { type: 'tick'; at: number; dt: number }
  /** `away`: the visitor is not at the landing any more, or the screen has turned. */
  | { type: 'skip' | 'refused' | 'ended' | 'away' | 'ready' | 'lost' | 'replay' }

/** Seconds without a new picture before the page goes on without the film. */
export const PATIENCE = 4

/** `seen`: earlier in this visit. `elsewhere`: the visitor does not start at the top. */
export function opening(o: { still: boolean; seen: boolean; elsewhere: boolean }): Boot {
  return {
    phase: o.still || o.seen || o.elsewhere ? 'page' : 'film',
    world: o.still ? 'none' : 'coming',
    over: false,
    at: 0,
    waited: 0,
  }
}

export function next(b: Boot, s: Signal): Boot {
  switch (s.type) {
    case 'ready':
      return b.world === 'coming' ? { ...b, world: 'ready' } : b
    case 'lost':
      return { ...b, world: 'none' }
    case 'replay':
      return { ...b, phase: 'film', over: false, at: 0, waited: 0 }
    case 'away':
      return b.phase === 'page' && b.world === 'coming' && b.over ? { ...b, over: false } : b
  }
  if (b.phase !== 'film') return b
  if (s.type === 'ended') return { ...b, phase: 'page', over: true }
  if (s.type !== 'tick') return { ...b, phase: 'page' }
  if (s.at > b.at + 0.01) return { ...b, at: s.at, waited: 0 }
  const waited = b.waited + s.dt
  return { ...b, waited, phase: waited >= PATIENCE ? 'page' : 'film' }
}

/** What fills the screen behind the words. */
export function screen(b: Boot): 'film' | 'world' | 'pictures' {
  if (b.phase === 'film') return 'film'
  if (b.world === 'coming') return b.over ? 'film' : 'pictures'
  return b.world === 'ready' ? 'world' : 'pictures'
}
