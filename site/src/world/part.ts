/** What one scene puts into the world. */

import type { WorldState } from './state'

export type Part = Pick<WorldState, 'tiles' | 'threads' | 'calm'> & Partial<Pick<WorldState, 'bumps' | 'slab'>>

export const together = (parts: readonly Part[]): Required<Omit<Part, 'slab'>> & Pick<Part, 'slab'> => ({
  tiles: parts.flatMap((p) => p.tiles),
  threads: parts.flatMap((p) => p.threads),
  calm: parts.flatMap((p) => p.calm),
  bumps: parts.flatMap((p) => p.bumps ?? []),
  slab: parts.find((p) => p.slab)?.slab,
})
