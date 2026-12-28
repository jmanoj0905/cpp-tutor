/** The player on the page, with its five recordings. */

import type { Player } from '../player'
import type { Packed } from '../player/trace'

/** Fetches it all, and opens the film's program one step before it goes wrong:
 * the same picture as on the window that brings it. */
export async function bringPlayer(place: HTMLElement, onStep: (bad: boolean) => void): Promise<Player> {
  const [{ mountPlayer }, { expand }, ...files] = await Promise.all([
    import('../player'),
    import('../player/trace'),
    import('../data/story.json'),
    import('../data/binary-search.json'),
    import('../data/reverse-list.json'),
    import('../data/recursion.json'),
    import('../data/edit-distance.json'),
  ])
  const runs = files.map((f) => expand(f.default as unknown as Packed))
  const bad = (id: string, step: number) => runs.find((r) => r.id === id)?.steps[step - 1]?.event === 'error'
  return mountPlayer(place, async () => runs, { id: 'story', step: 10, onChange: ({ id, step }) => onStep(bad(id, step)) })
}
