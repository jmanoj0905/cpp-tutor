/** The bench for the 3D world, driven by tools/film.mjs and tools/stills.mjs. */

import glyphsUrl from './assets/glyphs.png'
import { plateDrawer } from './film/plate'
import { FILM } from './film/cues'
import { type FilmState, filmState } from './film/timeline'
import { BEST, FULL, LIGHT, Renderer } from './render/renderer'
import { loadShots } from './render/shots'
import { filmTrack } from './sound/film'
import { type Cut, landing } from './world/landing'
import type { WorldState } from './world/state'
import { worldAt } from './world/story'

const canvas = document.querySelector('canvas')!
const image = await createImageBitmap(await (await fetch(glyphsUrl)).blob(), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' })
const query = new URLSearchParams(location.search)
const renderer = new Renderer(canvas, { best: BEST, light: LIGHT }[query.get('quality') ?? ''] ?? FULL, image)
const plate = plateDrawer(renderer)
renderer.extra = (s) => {
  const p = (s as FilmState).plate
  if (p) plate(p)
}
await Promise.all([renderer.ready(), loadShots(renderer)])

let target: ReturnType<Renderer['filmTarget']> | null = null
let pixels = new Uint8Array(0)

const states: Record<string, (...a: never[]) => WorldState> = {
  landing: (aspect: number) => landing(aspect),
  film: (t: number, cut: Cut) => filmState(t, cut),
  page: (u: number, aspect: number) => worldAt(u, aspect),
}

const lab = {
  renderer,
  film: FILM,
  size(width: number, height: number): void {
    renderer.resize(width, height)
    target?.sum.destroy()
    target?.one.destroy()
    target = null
  },
  /** Draws a state live, or with `samples` at film quality. */
  draw(name: string, args: unknown[], samples = 0): void {
    const state = states[name]!(...(args as never[]))
    if (samples) renderer.film(() => state, 0, 0, samples, (target ??= renderer.filmTarget()))
    else renderer.live(state)
  },
  /** One frame of the film, the shutter open for `shutter` seconds. */
  frame(t: number, cut: Cut, samples: number, shutter: number, grain: number): void {
    renderer.film((at) => filmState(Math.max(at, 0), cut), t, t < FILM.join ? shutter : 0, samples, (target ??= renderer.filmTarget()), grain)
  },
  /** The film's sound: both sides, one number after the other. */
  async sound(cut: Cut, url: string): Promise<number> {
    const track = await filmTrack(cut)
    const [l, r] = [track.getChannelData(0), track.getChannelData(1)]
    const both = new Float32Array(l.length * 2)
    for (let i = 0; i < l.length; i++) both.set([l[i]!, r[i]!], i * 2)
    await fetch(url, { method: 'POST', body: both, mode: 'no-cors' })
    return track.sampleRate
  },
  /** Tiles of the field in the last picture. */
  count: (): number => renderer.field.near.count + renderer.field.far.count,
  picture: (): string => canvas.toDataURL('image/png'),
  /** Hands the picture over as it is, the last row first. */
  async send(url: string): Promise<void> {
    const gl = renderer.gl
    const size = canvas.width * canvas.height * 4
    if (pixels.length !== size) pixels = new Uint8Array(size)
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    gl.readPixels(0, 0, canvas.width, canvas.height, gl.RGBA, gl.UNSIGNED_BYTE, pixels)
    await fetch(url, { method: 'POST', body: pixels, mode: 'no-cors' })
  },
  /** Milliseconds a live frame takes, the graphics card included. */
  time(name: string, args: unknown[], frames = 60): number {
    const gl = renderer.gl
    const state = states[name]!(...(args as never[]))
    const wait = () => gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4))
    for (let i = 0; i < 5; i++) renderer.live(state)
    wait()
    const from = performance.now()
    for (let i = 0; i < frames; i++) renderer.live(state)
    wait()
    return (performance.now() - from) / frames
  },
}
export type Lab = typeof lab
Object.assign(window, { lab })
document.documentElement.dataset.ready = ''
