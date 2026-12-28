import { readFileSync } from 'node:fs'
import { describe, expect, test } from 'vitest'
import { ADVANCE, DOT } from '../src/film/plate'
import { FILM, captions } from '../src/film/cues'
import { filmState } from '../src/film/timeline'
import { type V3, bezier, sub } from '../src/gl/math'
import { basis, eye, project } from '../src/world/camera'
import { CUTS, type Cut, landing } from '../src/world/landing'
import { TOP } from '../src/world/state'

const source = readFileSync(new URL('../programs/story.cpp', import.meta.url), 'utf8')
const cuts: Cut[] = ['wide', 'tall']

describe.each(cuts)('the %s film', (cut) => {
  const { aspect } = CUTS[cut]

  test('ends on the picture the page begins with', () => {
    const page = landing(aspect)
    for (const t of [FILM.join, FILM.join + 0.2, FILM.seconds]) {
      const s = filmState(t, cut)
      expect(s.plate).toBeUndefined()
      expect(s.waves).toEqual([])
      expect(s.face).toBe(page.face)
      expect(s.mood).toEqual(page.mood)
      expect(s.tiles).toEqual(page.tiles)
      expect(s.threads).toEqual(page.threads)
      expect(s.calm).toEqual(page.calm)
      expect(s.lit).toEqual(page.lit)
      expect(s.veil).toEqual(page.veil)
      const numbers = (x: typeof s.shot) => [...x.at, x.yaw, x.pitch, x.dist, x.fov, ...x.shift, x.lens, x.focus]
      numbers(s.shot).forEach((v, i) => expect(v).toBeCloseTo(numbers(page.shot)[i]!, 6))
    }
  })

  test("the air thickens as the page's words come in", () => {
    const thick = (t: number) => filmState(t, cut).veil?.[2] ?? 0
    expect(thick(FILM.words - 0.3)).toBe(0)
    expect(thick(FILM.words + 0.4)).toBeGreaterThan(0.1)
    expect(thick(FILM.join - 0.02)).toBeCloseTo(landing(aspect).veil![2], 6)
  })

  test('the thread comes down on the first cell', () => {
    const s = filmState(FILM.landed, cut)
    const tip = bezier(s.threads[0]!.curve, s.threads[0]!.to)
    const cell = s.tiles[0]!
    expect(s.threads[0]!.to).toBeCloseTo(1, 3)
    expect(Math.abs(tip[0] - cell.at[0])).toBeLessThan(0.475)
    expect(Math.abs(tip[2] - cell.at[2])).toBeLessThan(0.475)
    expect(tip[1] - (cell.at[1] + TOP)).toBeLessThan(0.06)
  })

  test('the camera falls through the dot', () => {
    // The moment it passes the plate.
    let [a, b] = [0, 3]
    const plate = filmState(0, cut).plate!
    for (let i = 0; i < 50; i++) {
      const m = (a + b) / 2
      if (eye(filmState(m, cut).shot)[1] > plate.y) a = m
      else b = m
    }
    const at = eye(filmState(b, cut).shot)
    const off = Math.hypot(at[0] - plate.dot[0], at[2] - plate.dot[1])
    expect(off).toBeLessThan(DOT.radius * plate.em * 0.3)
  })

  test('the hole is seen opening round the camera', () => {
    // How far the rim is from the middle, in half heights, over time: from a
    // tenth of the picture to off screen takes a while.
    const plate = filmState(0, cut).plate!
    const rim = (t: number) => {
      const s = filmState(t, cut)
      const away = eye(s.shot)[1] - plate.y
      return away <= 0 ? Infinity : (DOT.radius * plate.em) / away / Math.tan((s.shot.fov * Math.PI) / 360)
    }
    let [from, to] = [0, 0]
    for (let t = 1; t < 2.4; t += 1 / 240) {
      if (!from && rim(t) > 0.1) from = t
      if (!to && rim(t) > 1.8) to = t
    }
    expect(to - from).toBeGreaterThan(0.3)
  })

  test('the camera never jumps', () => {
    const h = 1 / 240
    const where = (t: number): V3 => eye(filmState(t, cut).shot)
    const back = (t: number): V3 => basis(filmState(t, cut).shot).back
    let last = sub(where(h), where(0))
    let turn = sub(back(h), back(0))
    for (let t = h; t < FILM.join; t += h) {
      const next = sub(where(t + h), where(t))
      const spin = sub(back(t + h), back(t))
      // Measured by how far off the ground is, or the plate until its rim has
      // left the picture.
      const s = filmState(t, cut)
      const above = eye(s.shot)[1] - (s.plate?.y ?? 0)
      const away = s.plate && above < 1 ? s.plate.y : Math.max(above, 1)
      expect(Math.hypot(...sub(next, last)) / h / h / away, `speed at ${t.toFixed(3)}`).toBeLessThan(60)
      expect(Math.hypot(...sub(spin, turn)) / h / h, `turn at ${t.toFixed(3)}`).toBeLessThan(14)
      last = next
      turn = spin
    }
  })

  test('the three lines that write stay up until the last has run', () => {
    const up = (t: number) => captions.filter((c) => t >= c.from && t < c.to).map((c) => c.code)
    expect(up(2.5)).toEqual(['int* p = new int[3];'])
    expect(up(3.4)).toEqual(['p[0] = 10;', 'p[1] = 20;'])
    expect(up(4.5)).toEqual(['p[0] = 10;', 'p[1] = 20;', 'p[2] = 30;'])
    expect(up(4.6)).toEqual([])
  })

  test('each value appears after its line does, on screen', () => {
    const lines = source.split('\n').map((l) => l.trim())
    let at = -1
    for (const c of captions) {
      expect(lines).toContain(c.code)
      expect(lines.indexOf(c.code)).toBeGreaterThan(at)
      at = lines.indexOf(c.code)
      expect(c.to).toBeGreaterThan(c.from)
    }
    const shows = (t: number) => filmState(t, cut).tiles.slice(0, 3).map((c) => ((c.turn as number) < -Math.PI * 0.99 ? c.bottom : c.top)?.text ?? '')
    const line = (n: number) => captions.find((c) => c.code.startsWith(`p[${n}]`))!
    expect(shows(line(0).from)).toEqual(['', '', ''])
    expect(shows(line(1).from)).toEqual(['10', '', ''])
    expect(shows(line(2).from)).toEqual(['10', '20', ''])
    expect(shows(line(2).to)).toEqual(['10', '20', '30'])
    for (const n of [0, 1, 2]) {
      const s = filmState(n < 2 ? line(n + 1).from : line(n).to, cut)
      const [x, y] = project(s.shot, aspect, s.tiles[n]!.at)
      expect(Math.max(Math.abs(x), Math.abs(y))).toBeLessThan(0.8)
    }
  })

  test('the first line is whole on narrower screens too', () => {
    // An iPad on its side, and a long phone. The film is cropped to them.
    const seen = (cut === 'wide' ? 4 / 3 : 390 / 844) / aspect
    for (const t of [0, 0.4]) {
      const s = filmState(t, cut)
      const { dot, yaw, em, lines, y } = s.plate!
      const longest = Math.max(...lines.map((l) => l.length))
      for (const chars of [0.5, 0.5 - longest]) {
        const along = chars * ADVANCE * em
        const [x] = project(s.shot, aspect, [dot[0] + Math.cos(yaw) * along, y, dot[1] - Math.sin(yaw) * along])
        expect(Math.abs((x + (1 - seen) * (1 - 2 * CUTS[cut].place[0])) / seen), `at ${t}`).toBeLessThan(1)
      }
    }
  })
})
