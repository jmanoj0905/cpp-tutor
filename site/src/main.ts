/** The page: film first, then a live world that follows the scrolling. */

import { facts } from './facts'
import { type Signal, next, opening, screen } from './page/boot'
import { Film, TALL } from './page/film'
import { clockAt, measure, scrollFor } from './page/scroll'
import type { Stage } from './page/stage'
import { Words } from './page/words'

const html = document.documentElement
const $ = <T extends Element = HTMLElement>(s: string): T => document.querySelector<T>(s)!
const beats = [...document.querySelectorAll<HTMLElement>('.beat')]
const world = $('.world')
const tall = matchMedia(TALL)

let state = opening({ still: html.classList.contains('still'), seen: !html.classList.contains('film'), elsewhere: scrollY > 2 })
let stage: Stage | null = null
let centres: number[] = []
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
    const at = Math.round(clockAt(centres, scrollY))
    html.classList.replace('live', 'still')
    layout()
    scrollTo(0, centres[at]!)
  }
  update()
}

function tone(u: number): string {
  if (state.phase === 'film') return film.at < 1.55 ? 'white' : film.at < 7.7 ? 'dark' : 'pink'
  return beats[Math.round(u)]!.dataset.tone!
}

function update(): void {
  const u = clockAt(centres, scrollY)
  words.show(state.phase === 'film' && !arrived ? null : u, tall.matches)
  html.dataset.tone = tone(u)
  html.classList.toggle('away', u > 0.5)
  stage?.to(u)
}

function layout(): void {
  centres = measure(beats)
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
  stage.to(clockAt(centres, scrollY), true)
  // The film hands over to a finished picture. Whoever skips it is not kept waiting.
  if (state.phase === 'film') await Promise.race([stage.rest(), leaving])
  tell({ type: 'ready' })
}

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
if (import.meta.env.DEV) Object.assign(window, { site: { go: (u: number) => scrollTo({ top: scrollFor(centres, u), behavior: 'instant' }) } })

if (state.phase === 'film') {
  // The film's first pictures go first.
  $('.world video').addEventListener('playing', () => void raise(), { once: true })
  void film.play(false)
} else {
  listen()
  void raise()
}
