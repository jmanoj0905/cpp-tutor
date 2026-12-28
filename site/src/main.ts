/** The page: film first, then a live world that follows the scrolling. */

import { facts } from './facts'
import { type Signal, next, opening, screen } from './page/boot'
import { Film, TALL } from './page/film'
import { bringPlayer } from './page/player'
import { type Rest, clockAt, measure, scrollFor } from './page/scroll'
import type { Stage } from './page/stage'
import { Words } from './page/words'
import { HANDED_OVER, type Panel } from './world/scenes/window'

const html = document.documentElement
const $ = <T extends Element = HTMLElement>(s: string): T => document.querySelector<T>(s)!
const beats = [...document.querySelectorAll<HTMLElement>('.beat')]
const world = $('.world')
const tall = matchMedia(TALL)

let state = opening({ still: html.classList.contains('still'), seen: !html.classList.contains('film'), elsewhere: scrollY > 2 })
let stage: Stage | null = null
let rests: Rest[] = [[0, 0]]
/** The film has reached the page's own words. */
let arrived = false

const words = new Words(beats)
const film = new Film($('.world video'), $('.caption'), tell, () => {
  if (arrived) return
  arrived = true
  update()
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
    left()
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

function tone(u: number): string {
  if (state.phase === 'film') return film.at < 1.55 ? 'white' : film.at < 7.7 ? 'dark' : 'pink'
  return beats[Math.round(u)]!.dataset.tone!
}

function update(): void {
  const u = clockAt(rests, scrollY)
  words.show(state.phase === 'film' && !arrived ? null : u, tall.matches)
  html.dataset.tone = tone(u)
  html.classList.toggle('away', u > 0.5)
  // The window and the player pass under the bar.
  html.classList.toggle('under', u > (tall.matches ? 12.35 : 12.9) && u < 13.85)
  stage?.to(u)
}

function layout(): void {
  rests = measure(beats, innerHeight)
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

let raised = false
let left = () => {}
const leaving = new Promise<void>((done) => (left = done))
/** Brings up the live world, once. */
async function raise(): Promise<void> {
  if (raised || state.world === 'none') return
  raised = true
  try {
    const { Stage } = await import('./page/stage')
    stage = await Stage.open($('.world canvas'))
  } catch (e) {
    console.warn('The page goes on with still pictures.', e)
    tell({ type: 'lost' })
    return
  }
  stage.panel = panel
  stage.drawn = (u) => place.classList.toggle('behind', !tall.matches && u < HANDED_OVER && u > 12)
  stage.cut(clockAt(rests, scrollY))
  // The film hands over to a finished picture. Whoever skips it is not kept waiting.
  if (state.phase === 'film') await Promise.race([stage.rest(), leaving])
  tell({ type: 'ready' })
}

const place = $('[data-player]')
/** Where on the screen the player is: the app's window lands on it. */
function panel(): Panel {
  const [b, w] = [place.getBoundingClientRect(), $('.world').getBoundingClientRect()]
  return [b.left / w.width, b.top / w.height, b.right / w.width, b.bottom / w.height]
}
let brought = false
function bring(): void {
  if (brought) return
  brought = true
  bringPlayer(place).catch((e) => {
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
  const at = e.target as HTMLElement
  const i = beats.findIndex((b) => b.contains(at))
  if (!html.classList.contains('live') || !at.matches(':focus-visible') || rests[i]![0] !== rests[i]![1]) return
  if (Math.abs(clockAt(rests, scrollY) - i) > 0.15) scrollTo({ top: rests[i]![0], behavior: 'instant' })
})

for (const a of document.querySelectorAll<HTMLAnchorElement>('[data-dmg]')) {
  const more = document.createElement('span')
  more.setAttribute('aria-hidden', 'true')
  more.textContent = `${(facts.dmgBytes / 1e6).toFixed(1)} MB, version ${facts.version}`
  a.append(more)
  if (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints < 2) a.href = facts.dmgUrl
}

world.dataset.screen = screen(state)
world.dataset.world = state.world
layout()
new ResizeObserver(layout).observe(document.body)
addEventListener(
  'scroll',
  () => {
    if (state.phase === 'film' && scrollY > 3) tell({ type: 'skip' })
    update()
  },
  { passive: true },
)
$('.skip').addEventListener('click', () => tell({ type: 'skip' }))
addEventListener('keydown', (e) => {
  if (state.phase === 'film' && !['Tab', 'Shift', 'Control', 'Alt', 'Meta'].includes(e.key)) tell({ type: 'skip' })
})
for (const b of document.querySelectorAll('.replay')) {
  b.addEventListener('click', () => {
    scrollTo({ top: 0, behavior: 'instant' })
    arrived = false
    tell({ type: 'replay' })
    void film.play(false)
  })
}
html.classList.add('ready')
if (import.meta.env.DEV) Object.assign(window, { site: { go: (u: number) => scrollTo({ top: scrollFor(rests, u), behavior: 'instant' }) } })

if (state.phase === 'film') {
  // The film's first pictures go first.
  $('.world video').addEventListener('playing', () => void raise(), { once: true })
  void film.play(false)
} else {
  listen()
  void raise()
}
