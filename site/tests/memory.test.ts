import { readFileSync } from 'node:fs'
import { expect, test } from 'vitest'
import { bezier } from '../src/gl/math'
import { type Cell, type Packed, expand, walk } from '../src/player/trace'
import { STORY, TALL, WIDE, atRest, memory } from '../src/world/memory'
import { TOP } from '../src/world/state'

const story = expand(JSON.parse(readFileSync(new URL('../src/data/story.json', import.meta.url), 'utf8')) as Packed)
const named = (step: number, name: string): Cell => story.steps[step - 1]!.frames[0]!.cells.find((c) => c.name === name)!
const elements = (step: number): Cell[] => {
  const all: Cell[] = []
  for (const h of story.steps[step - 1]!.heap) walk(h, (c) => c.kind === 'scalar' && all.push(c))
  return all
}

test('every label in the world was recorded', () => {
  expect(elements(6).map((c) => c.value)).toEqual(STORY.values)
  expect(elements(6).map((c) => c.address)).toEqual(STORY.cells)
  expect(elements(10)[2]!.value).toBe(STORY.last)
  expect(named(6, 'p').address).toBe(STORY.p)
  expect(named(7, 'best').address).toBe(STORY.best)
  expect(named(6, 'p').at).toBe(STORY.cells[0])
  expect([7, 8, 9].map((s) => named(s, 'best').at)).toEqual(STORY.cells)
  const bytes = STORY.bytes.split(' ').map((b) => parseInt(b, 16))
  expect(bytes.reduce((n, b, i) => n + b * 256 ** i, 0)).toBe(10)
})

test('neighbours in memory stand side by side', () => {
  for (const at of [WIDE, TALL]) {
    // best is eight bytes, two tiles, after p.
    expect((Number(STORY.best) - Number(STORY.p)) / 4).toBe(at.best[0] - at.p[0])
    expect(at.best[1]).toBe(at.p[1])
  }
})

test('a pointer lands on its element, on the face that shows', () => {
  for (const at of [WIDE, TALL]) {
    for (const element of [0, 1, 2]) {
      const m = memory({ ...atRest(at), best: { rise: 1, thread: 1, at: element } })
      const end = bezier(m.threads[1]!.curve, 1)
      const cell = m.tiles[element]!
      expect(Math.abs(end[0] - cell.at[0])).toBeLessThan(0.475)
      expect(Math.abs(end[2] - cell.at[2])).toBeLessThan(0.475)
      expect(end[1]).toBeCloseTo(cell.at[1] + TOP, 5)
    }
  }
})

test('between two elements the end is in the air', () => {
  const m = memory({ ...atRest(WIDE), best: { rise: 1, thread: 1, at: 0.5 } })
  expect(bezier(m.threads[1]!.curve, 1)[1]).toBeGreaterThan(m.tiles[0]!.at[1] + TOP + 0.2)
})

test('a tile that turns shows its other side after half a turn and stays in its place', () => {
  const at = (turned: number) => memory({ ...atRest(WIDE), cells: [{ rise: 1, up: '10', under: '99', turned }, { rise: 1 }, { rise: 1 }] }).tiles[0]!
  expect(at(0).turn).toBeCloseTo(0)
  expect(Math.abs(at(1).turn as number)).toBeCloseTo(Math.PI)
  at(1).at.forEach((v, i) => expect(v).toBeCloseTo(at(0).at[i]!))
  // Half way over it is clear of its neighbours.
  expect(at(0.5).at[1] - 0.475).toBeGreaterThan(TOP)
})

test('what has not risen is part of the field', () => {
  const m = memory({ ...atRest(WIDE), cells: [{ rise: 0 }, { rise: 0 }, { rise: 0 }], p: { rise: 0, thread: 0 } })
  expect(m.tiles).toHaveLength(0)
  expect(m.threads).toHaveLength(0)
})

test('a second half turn brings the first side back', () => {
  const at = (turned: number) => memory({ ...atRest(WIDE), cells: [{ rise: 1, up: '10', under: '99', turned }, { rise: 1 }, { rise: 1 }] }).tiles[0]!
  expect(Math.cos(at(2).turn as number)).toBeCloseTo(1)
  expect(at(1.5).at[1]).toBeCloseTo(at(0.5).at[1])
})

test('an arrow makes room for the tile that turns under it', () => {
  const end = (turned: number) => {
    const m = memory({ ...atRest(WIDE), cells: [{ rise: 1, up: '10', under: '99', turned }, { rise: 1 }, { rise: 1 }] })
    return bezier(m.threads[0]!.curve, 1)[1]
  }
  expect(end(1)).toBeCloseTo(end(0))
  // A tile half way over reaches as high as it is deep.
  const half = memory({ ...atRest(WIDE), cells: [{ rise: 1, turned: 0.5 }, { rise: 1 }, { rise: 1 }] }).tiles[0]!
  expect(end(0.5)).toBeGreaterThan(half.at[1] + 0.475)
})
