/** The player on the page, with its five recordings. */

import type { Player } from '../player'
import type { Packed } from '../player/trace'

/** Fetches it all, and opens the film's program one step before it goes wrong:
 * the same picture as on the window that brings it. */
export async function bringPlayer(place: HTMLElement): Promise<Player> {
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
  return mountPlayer(place, async () => runs, { id: 'story', step: 10 })
}
