import { describe, expect, it } from 'vitest'
import { FILM, captions } from '../src/film/cues'
import { filmState } from '../src/film/timeline'
import { type Heard, Ear } from '../src/sound/ear'
import { ORDER, VALUES } from '../src/world/scenes/table'
import type { WorldState } from '../src/world/state'
import { worldAt } from '../src/world/story'

/** Everything heard on the way, with when. */
function listen(from: number, to: number, step: number, at: (t: number) => WorldState) {
  const ear = new Ear()
  const all: (Heard & { t: number })[] = []
  let moved = 0
  const n = Math.round((to - from) / step)
  for (let i = 0; i <= n; i++) {
    const t = from + ((to - from) * i) / n
    const { heard, moved: m } = ear.hear(at(t))
    all.push(...heard.map((h) => ({ ...h, t })))
    moved = Math.max(moved, m)
  }
  const of = <K extends Heard['kind']>(kind: K) => all.filter((h): h is Extract<Heard, { kind: K }> & { t: number } => h.kind === kind)
  return { all, of, moved }
}
const film = listen(0, FILM.seconds, 1 / 240, (t) => filmState(t, 'wide'))
const page = (from: number, to: number, aspect = 1.6) => listen(from, to, (to > from ? 1 : -1) * 0.004, (u) => worldAt(u, aspect))

describe('the film, as it is heard', () => {
  it('says each value as its line is shown', () => {
    const said = film.of('says').filter((h) => /^\d+$/.test(h.text))
    expect(said.map((h) => h.text)).toEqual(['10', '20', '30'])
    said.forEach((h, i) => {
      const line = captions[i + 1]!
      expect(line.code).toContain(`= ${h.text};`)
      expect(h.t).toBeGreaterThan(line.from - 0.05)
      expect(h.t).toBeLessThan(line.to)
    })
  })
  it('has the thread land once, when the picture does', () => {
    const lands = film.of('lands')
    expect(lands).toHaveLength(1)
    expect(Math.abs(lands[0]!.t - FILM.landed)).toBeLessThan(0.12)
  })
  it('has the field turn over in one wave that goes away', () => {
    const wave = film.of('wave')
    expect(wave[0]!.t).toBeGreaterThan(FILM.landed)
    expect(wave.at(-1)!.t).toBeLessThan(9.4)
    expect(wave.at(-1)!.far).toBeGreaterThan(wave[20]!.far + 20)
  })
  it('is quiet once nothing moves', () => {
    expect(film.all.filter((h) => h.t > 9.4)).toEqual([])
  })
  it('is loudest in the fall', () => {
    const fall = listen(1.2, 2.4, 1 / 240, (t) => filmState(t, 'wide')).moved
    const rest = listen(3, 4, 1 / 240, (t) => filmState(t, 'wide')).moved
    expect(fall).toBeGreaterThan(rest * 20)
  })
})

describe('the page, as it is heard', () => {
  it('has the 30 turn over to 90', () => {
    const { of } = page(3.1, 3.95)
    expect(of('says').map((h) => h.text)).toEqual(['90'])
    expect(of('tile')).toHaveLength(1)
  })
  it('has the tile turn back when the page is scrolled back', () => {
    const { of } = page(3.95, 3.1)
    expect(of('says').map((h) => h.text)).toEqual(['30'])
    expect(of('tile')).toHaveLength(1)
  })
  it('has best land at each step it makes', () => {
    expect(page(2.3, 3).of('lands')).toHaveLength(2)
  })
  it('plays the table: every entry as it is worked out', () => {
    const { of } = page(10.62, 11)
    expect(of('says').map((h) => +h.text)).toEqual(ORDER.map(([i, j]) => VALUES[i]![j]!))
  })
  it('does not shout when many things appear at once', () => {
    for (const [from, to] of [[10.4, 10.64], [6.4, 7], [13.4, 14.1]]) {
      const { all } = page(from!, to!)
      const at = new Map<number, number>()
      for (const h of all) if (h.kind !== 'wave') at.set(h.t, (at.get(h.t) ?? 0) + 1)
      expect(Math.max(0, ...at.values()), `${from} to ${to}`).toBeLessThan(7)
    }
  })
  it('stands the logo up tile by tile', () => {
    expect(page(16.6, 17).of('tile').length).toBeGreaterThan(100)
  })
  it('hears the window go round three times', () => {
    expect(page(12, 12.9).of('window')).toHaveLength(3)
  })
  it('puts what is on the left on the left', () => {
    const p = page(1.3, 2).of('lands')
    expect(p.length).toBeGreaterThan(0)
    for (const h of page(9.4, 10.5).all) if ('pan' in h) expect(Math.abs(h.pan)).toBeLessThanOrEqual(1)
  })
  it('says nothing about a cut, nor about the same picture twice', () => {
    const ear = new Ear()
    ear.hear(worldAt(0, 1.6))
    expect(ear.hear(worldAt(0, 1.6)).heard).toEqual([])
    const cut = ear.hear(worldAt(14, 1.6))
    expect(cut).toEqual({ heard: [], moved: 0 })
  })
})
