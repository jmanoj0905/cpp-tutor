import { describe, expect, test } from 'vitest'
import { type Shot, clear, coverShot, eye, frameShot, ground, project, shotPath, taller } from '../src/world/camera'
import type { V3 } from '../src/gl/math'
import { Follow, ease, seg } from '../src/world/clock'

const shot: Shot = { at: [1, 0.5, -2], yaw: 0.4, pitch: 0.35, dist: 14, fov: 25, shift: [0.2, -0.1], lens: 0.09, focus: 0 }
const points: V3[] = [
  [0, 0, 0],
  [3, 0.7, -1],
  [-4, 0, 2],
  [6, 1, -9],
]

describe('coverShot shows the film as object-fit: cover does', () => {
  const film = 16 / 9
  const places: [number, number][] = [
    [0.5, 0.5],
    [0.55, 0.9],
    [0, 1],
  ]
  test.each([0.46, 0.75, 1, 1.5, 16 / 9, 2, 2.4])('aspect %s', (view) => {
    for (const [ox, oy] of places) {
      const c = coverShot(shot, film, view, [ox, oy])
      // The size of the video when the box is `view` wide and 1 high.
      const [w, h] = view < film ? [film, 1] : [view, view / film]
      for (const p of points) {
        const a = project(shot, film, p)
        const b = project(c, view, p)
        const left = (view - w) * ox + (w * (a[0] + 1)) / 2
        const top = (1 - h) * oy + (h * (1 - a[1])) / 2
        expect((view * (b[0] + 1)) / 2).toBeCloseTo(left, 6)
        expect((1 - b[1]) / 2).toBeCloseTo(top, 6)
      }
    }
  })
})

describe('frameShot puts the box in its part of the screen', () => {
  const box: [V3, V3] = [
    [1.5, 0, -1.5],
    [4.5, 0.8, -0.5],
  ]
  test.each([0.46, 0.75, 1.33, 1.78, 2.4])('aspect %s', (aspect) => {
    const rect = [0.4, 0.3, 0.95, 0.8] as const
    const s = frameShot({ box, rect, yaw: -0.3, pitch: 0.4, fov: 24, lens: 0.1 }, aspect)
    let [x0, y0, x1, y1] = [9, 9, -9, -9]
    for (let i = 0; i < 8; i++) {
      const p = project(s, aspect, [box[i & 1]![0], box[(i >> 1) & 1]![1], box[(i >> 2) & 1]![2]])
      const x = (p[0] + 1) / 2
      const y = (1 - p[1]) / 2
      x0 = Math.min(x0, x)
      x1 = Math.max(x1, x)
      y0 = Math.min(y0, y)
      y1 = Math.max(y1, y)
    }
    expect(x0).toBeGreaterThan(rect[0] - 0.01)
    expect(y0).toBeGreaterThan(rect[1] - 0.01)
    expect(x1).toBeLessThan(rect[2] + 0.01)
    expect(y1).toBeLessThan(rect[3] + 0.01)
    // And fills it one way or the other.
    expect(Math.max((x1 - x0) / (rect[2] - rect[0]), (y1 - y0) / (rect[3] - rect[1]))).toBeGreaterThan(0.98)
  })
})

describe('clear moves a framed box below the words that would lie on it', () => {
  const box: [V3, V3] = [[1.5, 0, -1.5], [4.5, 0.8, -0.5]]
  const rect = [0.1, 0.4, 0.95, 0.9] as const
  const within = (s: Shot, aspect: number) => {
    const at = Array.from({ length: 8 }, (_, i) => project(s, aspect, [box[i & 1]![0], box[(i >> 1) & 1]![1], box[(i >> 2) & 1]![2]]))
    return [Math.min(...at.map((p) => (p[0] + 1) / 2)), Math.min(...at.map((p) => (1 - p[1]) / 2)), Math.max(...at.map((p) => (p[0] + 1) / 2)), Math.max(...at.map((p) => (1 - p[1]) / 2))] as const
  }
  test.each([0.46, 0.6, 1.33, 2.4])('aspect %s', (aspect) => {
    const s = frameShot({ box, rect, yaw: 0.2, pitch: 0.5, fov: 30 }, aspect)
    const [l, t, r, b] = within(clear(s, [0.6, 0.6]), aspect)
    expect(t).toBeGreaterThan(0.6 - 0.001)
    expect(l).toBeGreaterThan(rect[0] - 0.01)
    expect(r).toBeLessThan(rect[2] + 0.01)
    expect(b).toBeLessThan(rect[3] + 0.01)
    // Still as large as it can be, and from the same place.
    expect(eye(clear(s, [0.6, 0.6]))).toEqual(eye(s))
  })
  test('goes beside them instead where that leaves it larger', () => {
    // A phone on its side: the words are as high as the screen.
    const s = frameShot({ box, rect, yaw: 0.2, pitch: 0.5, fov: 30 }, 2.16)
    const [l0, , r0] = within(s, 2.16)
    const [l, t, r, b] = within(clear(s, [0.4, 0.97]), 2.16)
    expect(l).toBeGreaterThan(0.4)
    expect(r).toBeLessThan(0.98)
    expect(t).toBeGreaterThan(rect[1] - 0.01)
    expect(b).toBeLessThan(rect[3] + 0.01)
    expect((r - l) / (r0 - l0)).toBeGreaterThan(0.6)
  })
  test('leaves it alone when they are beside it, or above', () => {
    const s = frameShot({ box, rect, yaw: 0.2, pitch: 0.5, fov: 30 }, 1.6)
    expect(clear(s, [0.09, 0.9])).toBe(s)
    expect(clear(s, [0.8, 0.39])).toBe(s)
    expect(clear(shot, [0.8, 0.9])).toBe(shot)
  })
  test('keeps it large enough to see', () => {
    const s = frameShot({ box, rect, yaw: 0.2, pitch: 0.5, fov: 30 }, 0.6)
    const [, t, , b] = within(clear(s, [0.9, 0.99]), 0.6)
    const [, t0, , b0] = within(s, 0.6)
    expect((b - t) / (b0 - t0)).toBeGreaterThan(0.35)
  })
})

test('taller shows the same picture in the upper part of a taller one', () => {
  for (const share of [0.88, 0.95, 1]) {
    const t = taller(shot, share)
    for (const p of points) {
      const [a, b] = [project(shot, 0.59, p), project(t, 0.59 * share, p)]
      expect(b[0]).toBeCloseTo(a[0], 6)
      expect((1 - b[1]) / 2).toBeCloseTo(((1 - a[1]) / 2) * share, 6)
    }
  }
})

describe('shotPath', () => {
  const keys = [0, 1, 1.4, 3].map((u, i) => ({
    u,
    shot: { ...shot, at: [i * 20, i % 2, -i * 7] as V3, yaw: i % 2, dist: [14, 5, 5, 40][i]! },
  }))
  const path = shotPath(keys)
  const flat = (s: Shot) => [...eye(s), ...s.at, s.fov, ...s.shift, s.lens]

  test('passes through its keys', () => {
    for (const k of keys) flat(path(k.u)).forEach((x, i) => expect(x).toBeCloseTo(flat(k.shot)[i]!, 5))
  })

  test('has no jump in place or speed', () => {
    const h = 1 / 600
    let last = flat(path(-0.1))
    let speed: number[] | null = null
    for (let u = -0.1 + h; u < 3.1; u += h) {
      const now = flat(path(u))
      const v = now.map((x, i) => (x - last[i]!) / h)
      if (speed) v.forEach((x, i) => expect(Math.abs(x - speed![i]!)).toBeLessThan(2.5))
      speed = v
      last = now
    }
  })

  test('stays put beyond its ends', () => {
    expect(flat(path(-5))).toEqual(flat(path(0)))
    expect(flat(path(9))).toEqual(flat(path(3)))
  })
})

test('Follow is the same at any frame rate', () => {
  const run = (hz: number) => {
    const f = new Follow(0, 11)
    f.target = 10
    for (let i = 0; i < hz / 2; i++) f.step(1 / hz)
    return f.value
  }
  expect(run(30)).toBeCloseTo(run(120), 3)
  expect(run(60)).toBeCloseTo(run(120), 3)
  expect(run(60)).toBeGreaterThan(9.9)
})

test('Follow comes to rest', () => {
  const f = new Follow(0, 11)
  f.target = 1
  for (let i = 0; i < 200; i++) f.step(1 / 60)
  expect(f.value).toBe(1)
  expect(f.moving).toBe(false)
})

test('eases start at 0, end at 1 and do not leave the range', () => {
  for (const f of Object.values(ease)) {
    expect(f(0)).toBeCloseTo(0, 6)
    expect(f(1)).toBeCloseTo(1, 6)
    for (let t = 0; t <= 1; t += 0.01) expect(f(t)).toBeGreaterThanOrEqual(-1e-9)
  }
  expect(seg(5, 4, 6)).toBe(0.5)
  expect(seg(3, 4, 6)).toBe(0)
  expect(seg(9, 4, 6)).toBe(1)
})

describe('the ground under a point of the screen', () => {
  const s: Shot = { ...shot, yaw: 0.3, pitch: 0.4, dist: 14, fov: 26, shift: [0.1, -0.2] }

  test('is where that point is drawn', () => {
    for (const [x, y] of [[0, 0], [-0.8, -0.6], [0.5, 0.2]] as const) {
      const p = ground(s, 1.6, x, y, 0.33)!
      expect(p[1]).toBeCloseTo(0.33)
      const back = project(s, 1.6, p)
      expect(back[0]).toBeCloseTo(x, 5)
      expect(back[1]).toBeCloseTo(y, 5)
    }
  })

  test('is nowhere above the horizon', () => {
    expect(ground({ ...s, pitch: 0.02 }, 1.6, 0, 0.9, 0.33)).toBeNull()
  })
})
