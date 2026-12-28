/** Runs the live world behind the page: draws while something moves, makes a
 * better picture once nothing does, and then rests. */

import glyphsUrl from '../assets/glyphs.png'
import { FULL, LIGHT, type Quality, Renderer } from '../render/renderer'
import { loadShots } from '../render/shots'
import { type Block, taller } from '../world/camera'
import { Follow, ease } from '../world/clock'
import type { WorldState } from '../world/state'
import type { Panel } from '../world/scenes/window'
import { worldAt } from '../world/story'
import { Governor } from './governor'

/** About 1.4 pixels for each CSS pixel on a 1440x900 screen. */
const PIXELS = 2.6e6
/** Pixels drawn for each CSS pixel, each way, when it cannot be more. */
const FLOOR = 0.6
/** Seconds the graphics card has to come back after it dropped everything. */
const GONE = 5
/** Further than this is a jump, not a scroll. */
const FAR = 2.5

const crispness = (w: number, h: number) => Math.min(devicePixelRatio, 2, Math.max(1, Math.sqrt(PIXELS / (w * h))))

export class Stage {
  private readonly clock = new Follow(0, 11)
  private readonly x = new Follow(0, 9)
  private readonly y = new Follow(0, 9)
  private readonly force = new Follow(0, 5)
  private readonly governor = new Governor(FLOOR / crispness(innerWidth, innerHeight))
  private readonly watch: ResizeObserver
  private state: WorldState | null = null
  private frame = 0
  private last = 0
  private stale = true
  private wasMoving = false
  /** Samples of the better picture for each frame, and how much of it shows. */
  private pace = 1
  private shown = 0
  private resized = -Infinity
  private shots = false
  /** Where on the screen the page's own player is, for the window to go to. */
  panel: () => Panel | undefined = () => undefined
  /** How much of the screen the words of each beat take. */
  words: readonly Block[] | undefined
  /** How much of the picture is on the screen: a phone's toolbar hides the rest. */
  share: () => number = () => 1
  /** Called whenever a new picture is up: where the clock is, and what it shows. */
  drawn: (u: number, state: WorldState) => void = () => {}
  /** Whether something else needs the graphics card. A better picture can wait. */
  busy: () => boolean = () => false
  /** Called when there is nothing to draw with any more. */
  gone: () => void = () => {}
  private readonly rested: (() => void)[] = []
  private away = 0

  private constructor(
    private readonly canvas: HTMLCanvasElement,
    private renderer: Renderer,
    private readonly glyphs: ImageBitmap,
  ) {
    this.watch = new ResizeObserver(() => this.redraw())
    this.watch.observe(canvas)
    canvas.addEventListener('webglcontextlost', this.lost)
    canvas.addEventListener('webglcontextrestored', this.found)
  }

  /** A phone takes the graphics card away from a page nobody looks at, and
   * gives it back later. Then everything has to be made again. */
  private readonly lost = (e: Event) => {
    // Without this it never comes back.
    e.preventDefault()
    this.canvas.style.visibility = 'hidden'
    clearInterval(this.away)
    let waited = 0
    this.away = window.setInterval(() => {
      if (!document.hidden && ++waited >= GONE) this.gone()
    }, 1000)
  }
  private readonly found = () => {
    clearInterval(this.away)
    this.change(this.renderer.quality).then(
      () => (this.canvas.style.visibility = ''),
      () => this.gone(),
    )
  }

  /** Fails without WebGL 2. Once it is `quiet` it stops the screen for a moment. */
  static async open(canvas: HTMLCanvasElement, quiet: () => Promise<void> | undefined): Promise<Stage> {
    const blob = await (await fetch(glyphsUrl)).blob()
    const glyphs = await createImageBitmap(blob, { colorSpaceConversion: 'none', premultiplyAlpha: 'none' })
    const renderer = new Renderer(canvas, FULL, glyphs)
    await renderer.ready()
    await quiet()
    // A dark beat, where threads glow, with the window in it.
    await renderer.warm({ ...worldAt(5, 1), slab: worldAt(12, 1).slab })
    if (renderer.lost) throw new Error('The graphics card went away at once.')
    return new Stage(canvas, renderer, glyphs)
  }

  /** Where the page is. It follows, or cuts when that is far away: nobody
   * wants to fly past ten beats in half a second. */
  to(u: number): void {
    if (Math.abs(u - this.clock.value) > FAR) return this.cut(u)
    this.clock.target = u
    this.dressed(u)
    this.wake()
  }

  /** Shows `u` at once, without a way there. */
  cut(u: number): void {
    this.clock.jump(u)
    this.dressed(u)
    this.redraw()
    cancelAnimationFrame(this.frame)
    this.tick(this.last)
  }

  private dressed(u: number): void {
    if (u > 9 && u < 14 && !this.shots) void this.dress()
  }

  /** Gets the pictures of the app, a few beats before they are needed. */
  private async dress(): Promise<void> {
    this.shots = true
    await loadShots(this.renderer).catch((e) => console.warn('The window stays empty.', e))
    this.redraw()
  }

  /** The visitor's pointer, -1 to 1, or null when it has left. */
  touch(at: { x: number; y: number } | null): void {
    if (at) {
      // It rises where the pointer is, instead of running there.
      if (this.force.value < 0.02) {
        this.x.jump(at.x)
        this.y.jump(at.y)
      }
      this.x.target = at.x
      this.y.target = at.y
    }
    this.force.target = at ? 1 : 0
    this.wake()
  }

  redraw(): void {
    this.stale = true
    this.wake()
  }

  /** Resolves when the picture is as good as it gets. */
  rest(): Promise<void> {
    this.wake()
    return new Promise((done) => this.rested.push(done))
  }

  destroy(): void {
    cancelAnimationFrame(this.frame)
    clearInterval(this.away)
    this.watch.disconnect()
    this.canvas.removeEventListener('webglcontextlost', this.lost)
    this.canvas.removeEventListener('webglcontextrestored', this.found)
    this.renderer.destroy()
  }

  private wake(): void {
    if (this.frame) return
    this.last = performance.now()
    this.wasMoving = false
    this.frame = requestAnimationFrame(this.tick)
  }

  private part = 1
  private draw(part: number): void {
    this.renderer.live(this.state!, part)
    if (part === this.part) return
    this.part = part
    this.canvas.dataset.part = part.toFixed(2)
  }

  private fit(now: number): void {
    const { clientWidth: w, clientHeight: h } = this.canvas
    if (!w || !h) return
    const crisp = crispness(innerWidth, innerHeight)
    const size = [Math.round(w * crisp), Math.round(h * crisp)] as const
    if (size[0] === this.canvas.width && size[1] === this.canvas.height) return
    // While a window is dragged, a few times a second is enough.
    if (now - this.resized < 120) {
      this.stale = true
      return
    }
    this.resized = now
    this.renderer.resize(...size)
  }

  private readonly tick = (now: number) => {
    this.frame = 0
    if (this.renderer.lost) return
    const gone = now - this.last
    const dt = Math.min(gone / 1000, 0.05)
    this.last = now
    const parts = [this.clock, this.x, this.y, this.force]
    const moving = parts.some((p) => p.moving)
    if (moving || this.stale) {
      this.stale = false
      this.fit(now)
      for (const p of parts) p.step(dt)
      const share = this.share()
      const touch = { x: this.x.value, y: this.y.value, force: this.force.value }
      const world = worldAt(this.clock.value, this.renderer.aspect / share, touch, this.panel(), this.words)
      const [right, bottom, thick] = world.veil!
      this.state = { ...world, shot: taller(world.shot, share), veil: [right, bottom * share, thick] }
      if (moving && this.wasMoving) this.governor.note(gone)
      this.draw(this.governor.part)
      this.drawn(this.clock.value, this.state)
      this.shown = 0
      // Too slow even at the lowest resolution.
      if (this.governor.beaten && this.renderer.quality !== LIGHT) void this.change(LIGHT)
    } else if (this.busy()) {
      return
    } else if (!this.renderer.refine(this.state!, this.pace)) {
      this.pace = gone < 19 ? Math.min(4, this.pace + 1) : Math.max(1, this.pace - 1)
    } else if (this.shown < 1 && this.renderer.quality.still) {
      this.shown = Math.min(1, this.shown + dt / 0.3)
      this.renderer.develop(this.state!, ease.inOut(this.shown))
    } else {
      // Nothing better to come: then at least all of its pixels.
      if (this.part < 1 && !this.renderer.quality.still) this.draw(1)
      for (const done of this.rested.splice(0)) done()
      return
    }
    this.wasMoving = moving
    this.frame = requestAnimationFrame(this.tick)
  }

  /** Draws with a new renderer from here on. */
  private async change(quality: Quality): Promise<void> {
    const next = new Renderer(this.canvas, quality, this.glyphs)
    this.governor.beaten = false
    await next.ready()
    if (!this.renderer.lost) this.renderer.release()
    this.renderer = next
    next.resize(this.canvas.width, this.canvas.height)
    this.canvas.toggleAttribute('data-light', quality === LIGHT)
    this.resized = -Infinity
    if (this.shots) void this.dress()
    this.redraw()
  }
}
