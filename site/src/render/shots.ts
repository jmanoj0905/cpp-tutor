/** The pictures of the app on the window's two sides. */

import calls from '../assets/shots/calls.webp'
import list from '../assets/shots/list.webp'
import story from '../assets/shots/story.webp'
import type { Picture } from '../world/scenes/window'
import type { Renderer } from './renderer'

const SHOTS: Record<Picture, string> = { story, list, calls }

/** Until one is there its side of the window is empty paper. */
export async function loadShots(renderer: Renderer): Promise<void> {
  await Promise.all(
    Object.entries(SHOTS).map(async ([name, url]) => {
      const picture = await createImageBitmap(await (await fetch(url)).blob())
      if (!renderer.lost) renderer.picture(name, picture)
      picture.close()
    }),
  )
}
