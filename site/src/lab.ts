/** The bench for the 3D world: `lab.html` with `?state=pink&shot=hero`. */

import glyphsUrl from './assets/glyphs.png'
import { FULL, LIGHT, Renderer } from './render/renderer'
import type { V3 } from './gl/math'
import { type Framing, type Shot, aim, frameShot } from './world/camera'
import { RAISED, int, pointer, thread } from './world/cast'
import { type Mood, dark, pink, white } from './world/moods'
import { FACE, TOP, type WorldState } from './world/state'

const RAD = Math.PI / 180
const shot = (from: [number, number, number], at: [number, number, number], fov: number, lens = 0.09): Shot => ({
  ...aim(from, at), fov, shift: [0, 0], lens, focus: 0,
})
export const SHOTS: Record<string, Shot> = {
  hero: shot([-3.4, 5.4, 17.5], [-0.6, 1.75, -3], 25, 0.05),
  macro: shot([-3.2, 4.6, 9.6], [2.6, 0.5, -0.9], 19, 0.12),
  close: shot([1.2, 2.2, 3.4], [2, 0.3, -1], 24, 0.05),
  above: { at: [0, 0, 0], yaw: 0, pitch: 80 * RAD, dist: 30, fov: 25, shift: [0, 0], lens: 0, focus: 0 },
}

export function study(moodName: string, shotName: string, wave = -1, change: Partial<Mood> = {}): WorldState {
  const night = moodName === 'dark'
  const glow = night ? 1 : 0
  const s: WorldState = {
    shot: SHOTS[shotName]!,
    mood: { ...{ dark, pink, white }[moodName]!, ...change },
    face: night ? FACE.ink : moodName === 'white' ? FACE.white : FACE.pink,
    waves: wave >= 0 ? [{ x: 2, z: -1, reach: wave, width: 5, to: night ? FACE.pink : FACE.ink, lift: 1.1, rough: 0.9 }] : [],
    bumps: [],
    calm: [[3, -1, 4], [-4, 2, 4]],
    tiles: [
      int(2, -1, { value: '10', address: '0x4e53080', glow }),
      int(3, -1, { value: '20', address: '0x4e53084', glow }),
      int(4, -1, { value: '30', address: '0x4e53088', glow }),
      pointer(-5, 2, 'p', { address: '0x1fff000ad0', shine: glow * 0.5 }),
    ],
    threads: [thread([-3.75, TOP + RAISED, 2], [1.58, TOP + RAISED, -1.05], { glow })],
    lit: { at: [0, 0, 0], size: 13 },
  }
  return s
}

/** The study in a framing given by numbers. */
export function framed(moodName: string, f: Framing & { cells?: V3; p?: V3 }, aspect: number): WorldState {
  const s = study(moodName, 'hero')
  s.shot = frameShot(f, aspect)
  if (f.cells) {
    const [x, , z] = f.cells
    const glow = moodName === 'dark' ? 1 : 0
    const [px, , pz] = f.p ?? [-5, 0, 2]
    s.tiles = [10, 20, 30].map((v, i) => int(x + i, z, { value: `${v}`, address: `0x4e530${80 + i * 4}`, glow }))
    s.tiles.push(pointer(px, pz, 'p', { address: '0x1fff000ad0', shine: glow * 0.5 }))
    s.threads = [thread([px + 1.25, TOP + RAISED, pz], [x - 0.42, TOP + RAISED, z - 0.05], { glow })]
    s.calm = [[x + 1, z, 4], [px, pz, 4]]
  }
  return s
}

const canvas = document.querySelector('canvas')!
const image = await createImageBitmap(await (await fetch(glyphsUrl)).blob(), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' })
const query = new URLSearchParams(location.search)
const renderer = new Renderer(canvas, query.get('quality') === 'light' ? LIGHT : FULL, image)
await renderer.ready()

Object.assign(window, {
  lab: {
    renderer,
    study,
    framed,
    /** Draws a state and hands the picture over. */
    async draw(state: WorldState, width: number, height: number, samples = 0): Promise<string> {
      renderer.resize(width, height)
      renderer.live(state)
      if (samples) {
        const target = renderer.filmTarget()
        renderer.film(() => state, 0, 0, samples, target)
        target.sum.destroy()
        target.one.destroy()
      }
      return canvas.toDataURL('image/png')
    },
    /** Milliseconds a live frame takes, the graphics card included. */
    time(state: WorldState, width: number, height: number, frames = 60): number {
      const gl = renderer.gl
      renderer.resize(width, height)
      const wait = () => gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4))
      for (let i = 0; i < 5; i++) renderer.live(state)
      wait()
      const from = performance.now()
      for (let i = 0; i < frames; i++) renderer.live(state)
      wait()
      return (performance.now() - from) / frames
    },
  },
})
document.documentElement.dataset.ready = ''
