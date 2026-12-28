/** The page: film first, then a live world that follows the scrolling. */

import { downloads } from './facts'
import { description, downloadFor } from './download'
import { type Signal, next, opening, screen } from './page/boot'
import { Film, TALL } from './page/film'
import { bringPlayer } from './page/player'
import { type Rest, clockAt, measure, moved, scrollFor } from './page/scroll'
import type { Sound } from './page/sound'
import type { Stage } from './page/stage'
import { Words, blocks } from './page/words'
import type { Tone } from './sound/voices'
import type { Block } from './world/camera'
import { HANDED_OVER, type Panel } from './world/scenes/window'

const html = document.documentElement
const $ = <T extends Element = HTMLElement>(s: string): T => document.querySelector<T>(s)!
const beats = [...document.querySelectorAll<HTMLElement>('.beat')]
const world = $('.world')
const tall = matchMedia(TALL)
/** The film is as large as what can be seen; the live picture goes on under a
 * phone's toolbar, for when that goes away. */
const screenBox = $('.world video')

/** Something that happens once, for others to wait for. */
function once(): { done: Promise<void>; settle: () => void } {
  let settle = () => {}
  return { done: new Promise<void>((r) => (settle = r)), settle }
}
/** The film is over, however that came. */
const over = once()
/** The visitor goes on, by skipping it or by scrolling, and is not kept waiting. */
const hurry = once()
let raised = false
/** Seconds that the live world may take once the film is over. */
const LATE = 12
/** Waits while the page can be seen: in a tab that nobody looks at, little gets done. */
const seconds = (n: number) =>
  new Promise<void>((done) => {
    const clock = setInterval(() => {
      if (document.hidden || --n > 0) return
      clearInterval(clock)
      done()
    }, 1000)
  })

let state = opening({ still: html.classList.contains('still'), seen: !html.classList.contains('film'), elsewhere: scrollY > 2 })
let stage: Stage | null = null
let rests: Rest[] = [[0, 0]]
/** The film has reached the page's own words. */
let arrived = false

const words = new Words(beats)
const place = $('[data-player]')
const film = new Film($('.world video'), $('.caption'), tell, () => {
  if (arrived) return
  arrived = true
  update()
  if (loud) sound?.arrive()
})

function tell(signal: Signal): void {
  const before = state
  state = next(state, signal)
  if (state === before) return
  const playing = state.phase === 'film'
  html.classList.toggle('film', playing)
  world.dataset.screen = screen(state)
  world.dataset.world = state.world
  if (before.phase === 'film' && !playing) {
    film.leave()
    over.settle()
    if (signal.type !== 'ended') hurry.settle()
    try {
      sessionStorage.setItem('film', 'seen')
    } catch {}
    void raise()
    // The pointer moves nothing until the live world has the screen.
    setTimeout(listen, 700)
  }
  if (state.world === 'none' && html.classList.contains('live')) {
    const at = Math.round(clockAt(rests, scrollY))
    html.classList.replace('live', 'still')
    layout()
    scrollTo(0, rests[at]![0])
  }
  update()
}

const sky = $<HTMLMetaElement>('meta[name=theme-color]')
/** The time of day: the colours of the words, and of the browser round the page. */
function dress(to: string): void {
  if (html.dataset.tone === to) return
  html.dataset.tone = to
  sky.content = getComputedStyle(html).getPropertyValue('--back')
}

function tone(u: number): string {
  if (state.phase === 'film') return film.at < 1.55 ? 'white' : film.at < 7.7 ? 'dark' : 'pink'
  return beats[Math.round(u)]!.dataset.tone!
}

function update(): void {
  scrolled = scrollY
  const u = clockAt(rests, scrolled)
  if (u > 0.3) tell({ type: 'away' })
  words.show(state.phase === 'film' && !arrived ? null : u, tall.matches)
  dress(tone(u))
  html.classList.toggle('away', u > 0.5)
  // The window and the player pass under the bar.
  html.classList.toggle('under', u > (tall.matches ? 12.35 : 12.9) && u < 13.85)
  if (u >= 13) place.classList.remove('behind')
  stage?.to(u)
  // The film brings its own sound, up to the page's words.
  sound?.day(state.phase === 'film' && !arrived ? null : (html.dataset.tone as Tone))
}

const button = $('.sound')
let loud = false
let sound: Sound | null = null
let speaker: AudioContext | null = null
/** Only ever from a click: nothing else may start sound. */
async function listenTo(on: boolean): Promise<void> {
  loud = on
  film.loud = on
  button.setAttribute('aria-pressed', String(on))
  button.lastElementChild!.textContent = on ? ' on' : ' off'
  if (!speaker) {
    speaker = new AudioContext()
    void speaker.resume()
    const { Sound } = await import('./page/sound')
    sound = new Sound(speaker)
    update()
  }
  sound?.turn(loud)
}
button.addEventListener('click', () => {
  listenTo(!loud).catch((e) => console.warn('The page stays silent.', e))
})
document.addEventListener('visibilitychange', () => loud && sound?.turn(!document.hidden))

/** The words' room on the screen; the camera keeps clear of it. */
let room: Block[] | undefined
/** How far the page was scrolled, and in a window of what size. */
let scrolled = scrollY
let frame = ''
function layout(): void {
  if (html.classList.contains('live')) {
    const { clientWidth: w, clientHeight: h } = screenBox
    // A phone's toolbar comes and goes: that changes nothing here, and must not
    // make the camera find its way again.
    const now = blocks(beats, w, h)
    if (String(now) !== String(room)) room = now
    for (const b of beats) {
      const words = b.querySelector<HTMLElement>('.words')!
      b.style.setProperty('--over', `${Math.max(0, words.offsetTop + words.offsetHeight + 24 - h)}px`)
    }
  }
  const [before, was] = [rests, frame]
  rests = measure(beats, innerHeight)
  if (stage) {
    stage.words = room
    stage.redraw()
  }
  // Every beat is somewhere else in a window of another size, or on a phone that
  // was turned. The landing is as high as the screen, whatever a toolbar does.
  frame = `${innerWidth} ${beats[0]!.offsetHeight}`
  if (was && was !== frame) scrollTo({ top: moved(before, rests, scrolled), behavior: 'instant' })
  update()
}

let listening = false
function listen(): void {
  if (listening || !matchMedia('(hover: hover)').matches || state.phase === 'film') return
  listening = true
  addEventListener('pointermove', (e) => {
    if (e.pointerType !== 'touch' && state.phase === 'page') stage?.touch({ x: (e.clientX / innerWidth) * 2 - 1, y: 1 - (e.clientY / innerHeight) * 2 })
  })
  html.addEventListener('pointerleave', () => stage?.touch(null))
}

/** Brings up the live world, once. When this is done it is out of the film's
 * way, with a picture as good as the film's last one. */
async function raise(): Promise<void> {
  if (raised || state.world === 'none') return
  raised = true
  const after = state.phase === 'film'
  const quiet = () => (film.running ? over.done : undefined)
  const wanted = () => state.world !== 'none'
  /** Once the film is over: that needs none of it. */
  const give = (why: unknown) => void (state.phase === 'film' ? over.done : Promise.resolve()).then(() => wanted() && pictures(why))
  const coming = import('./page/stage').then(({ Stage }) => Stage.open($('.world canvas'), quiet))
  const late = (after ? over.done : Promise.resolve())
    .then(() => seconds(LATE))
    .then(() => Promise.reject(new Error(`Nothing after ${LATE} seconds.`)))
  try {
    stage = await Promise.race([coming, late])
  } catch (e) {
    give(e)
    // Should it come after all, it goes again.
    coming.then((s) => s.destroy(), () => {})
    return
  }
  if (!wanted()) return pictures()
  stage.panel = panel
  stage.words = room
  stage.share = () => screenBox.clientHeight / $('.world canvas').clientHeight
  stage.gone = () => give('The graphics card is gone.')
  stage.drawn = (u, world) => {
    place.classList.toggle('behind', !tall.matches && u < HANDED_OVER && u > 12)
    if (loud) sound?.drawn(world)
  }
  stage.busy = () => film.running
  await quiet()
  stage?.cut(clockAt(rests, scrollY))
  if (after) await Promise.race([stage?.rest(), hurry.done])
  tell({ type: 'ready' })
}

/** Goes on with still pictures instead of the live world. */
function pictures(why?: unknown): void {
  if (why) console.warn('The page goes on with still pictures:', why)
  stage?.destroy()
  stage = null
  tell({ type: 'skip' })
  tell({ type: 'lost' })
}
// Asked for while the page is open.
const calm = matchMedia('(prefers-reduced-motion: reduce)')
calm.addEventListener('change', () => calm.matches && state.world !== 'none' && pictures())

/** Where on the screen the player is: the app's window lands on it. */
function panel(): Panel {
  const b = place.getBoundingClientRect()
  const [w, h] = [screenBox.clientWidth, screenBox.clientHeight]
  return [b.left / w, b.top / h, b.right / w, b.bottom / h]
}
let brought = false
function bring(): void {
  if (brought) return
  brought = true
  let opened = false
  bringPlayer(place, (bad) => {
    // Its first step is not the visitor's.
    if (opened && loud) sound?.step(bad)
    opened = true
  }).catch((e) => {
    console.warn('The player did not load.', e)
    place.textContent = 'The player did not load. Reload the page to try again.'
  })
}
// A few screens before it comes into view, or once there is nothing else to do.
new IntersectionObserver((seen, o) => {
  if (!seen.some((e) => e.isIntersecting)) return
  o.disconnect()
  bring()
}, { rootMargin: '400% 0px' }).observe(place)

/** Cuts to a beat, softly, instead of flying past all that is in between. */
function go(i: number): void {
  tell({ type: 'skip' })
  const cut = () => {
    scrollTo({ top: rests[i]![0], behavior: 'instant' })
    stage?.cut(i)
    update()
    beats[i]!.querySelector<HTMLElement>('h1, h2')!.focus({ preventScroll: true })
  }
  if (!document.startViewTransition) return cut()
  // The new words wait until the old ones are gone.
  html.style.setProperty('--late', '0.28s')
  const change = document.startViewTransition(cut)
  change.ready.catch(() => {})
  void change.finished.finally(() => html.style.removeProperty('--late'))
}
document.addEventListener('click', (e) => {
  const a = (e.target as Element).closest<HTMLAnchorElement>('a[href^="#"]')
  const i = a ? beats.findIndex((b) => `#${b.id}` === a.hash) : -1
  // With still pictures the browser's own way is right.
  if (i < 0 || !html.classList.contains('live') || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
  e.preventDefault()
  const to = i ? a!.hash : ''
  if (location.hash !== to) history.pushState(null, '', to || location.pathname + location.search)
  go(i)
})
// Whoever comes to a link with the keyboard gets the whole beat it is in.
$('main').addEventListener('focusin', (e) => {
  // Behind the film they cannot be seen.
  tell({ type: 'skip' })
  const at = e.target as HTMLElement
  const i = beats.findIndex((b) => b.contains(at))
  if (!html.classList.contains('live') || !at.matches(':focus-visible') || rests[i]![0] !== rests[i]![1]) return
  if (Math.abs(clockAt(rests, scrollY) - i) > 0.15) scrollTo({ top: rests[i]![0], behavior: 'instant' })
})

declare const __APP_VERSION__: string
void downloadFor(navigator, downloads(__APP_VERSION__)).then((file) => {
  if (!file) return
  for (const a of document.querySelectorAll<HTMLAnchorElement>('[data-download]')) {
    a.href = file.url
    a.firstElementChild!.textContent = `Download for ${file.system}`
    a.lastElementChild!.textContent = description(file)
  }
})

world.dataset.screen = screen(state)
world.dataset.world = state.world
layout()
// Only what the layout does not change itself: the words, and the player's section.
const sizes = new ResizeObserver(layout)
for (const e of document.querySelectorAll('.words, [data-beat=try] .held')) sizes.observe(e)
addEventListener('resize', layout)
// The film has another shape now, or its last picture has.
tall.addEventListener('change', () => (tell({ type: 'skip' }), tell({ type: 'away' })))
void document.fonts.ready.then(layout)
addEventListener(
  'scroll',
  () => {
    if (scrollY > 3) {
      tell({ type: 'skip' })
      hurry.settle()
    }
    update()
  },
  { passive: true },
)
$('.skip').addEventListener('click', () => tell({ type: 'skip' }))
const SKIPS = ['Escape', 'Enter', ' ', 'ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft', 'PageDown', 'PageUp', 'Home', 'End']
addEventListener('keydown', (e) => {
  if (state.phase !== 'film' || !SKIPS.includes(e.key) || e.metaKey || e.ctrlKey || e.altKey) return
  // The buttons have their own use for the others.
  if (e.key !== 'Escape' && (e.target as Element).closest('a, button')) return
  // It must not scroll as well.
  e.preventDefault()
  tell({ type: 'skip' })
})
for (const b of document.querySelectorAll('.replay')) {
  b.addEventListener('click', () => {
    scrollTo({ top: 0, behavior: 'instant' })
    arrived = false
    tell({ type: 'replay' })
    void film.play()
  })
}
html.classList.add('ready')
if (import.meta.env.DEV) Object.assign(window, { site: { go: (u: number) => scrollTo({ top: scrollFor(rests, u), behavior: 'instant' }) } })

if (state.phase === 'film') {
  // The live world stops the graphics card for a moment. Better before than in it.
  void film.play(raise())
} else {
  listen()
  void raise()
}
