import { describe, expect, test } from 'vitest'
import { type Cells, Field, cellAt } from '../src/world/field'
import { FACE, TOP, type Wave } from '../src/world/state'

const wave = (reach: number, o: Partial<Wave> = {}): Wave => ({ x: 0, z: 0, reach, width: 3.4, to: FACE.pink, lift: 1.15, rough: 1.2, ...o })
const cells = (waves: Wave[], o: Partial<Cells> = {}): Cells => ({ face: FACE.ink, waves, bumps: [], calm: [], ...o })

describe('a wave', () => {
  test('leaves every tile it has passed flat, with the new side up', () => {
    const s = cells([wave(60)])
    for (let i = -20; i <= 20; i++) {
      for (let k = -20; k <= 20; k++) {
        const c = cellAt(s, i, k)
        expect(c.turn).toBe(0)
        expect(c.up).toBe(FACE.pink)
        expect(Math.abs(c.lift)).toBeLessThan(0.25)
      }
    }
  })

  test('has not touched what is ahead of it', () => {
    const c = cellAt(cells([wave(3)]), 20, 0)
    expect([c.up, c.down, c.turn]).toEqual([FACE.ink, FACE.ink, 0])
  })

  test('lifts a tile clear of its neighbours before it stands on edge', () => {
    const half = Math.hypot(0.475, TOP)
    for (let r = 0; r < 14; r += 0.05) {
      const c = cellAt(cells([wave(r, { rough: 0 })]), 7, 0)
      // The lowest corner of a tile turned by `turn`, against the field's top.
      const reach = 0.475 * Math.abs(Math.sin(c.turn)) + TOP * Math.abs(Math.cos(c.turn))
      expect(reach).toBeLessThanOrEqual(half)
      if (Math.abs(Math.sin(c.turn)) > 0.9) expect(c.lift - reach).toBeGreaterThan(TOP - 0.05)
    }
  })

  test('turns once, one way', () => {
    let last = 0
    for (let r = 0; r < 14; r += 0.05) {
      const c = cellAt(cells([wave(r)]), 5, 2)
      const turned = c.up === FACE.pink && c.down === FACE.pink ? Math.PI : -c.turn
      expect(turned).toBeGreaterThanOrEqual(last - 1e-9)
      last = turned
    }
    expect(last).toBe(Math.PI)
  })

  test('the next wave starts from the side the last one left', () => {
    const c = cellAt(cells([wave(90), wave(5, { to: FACE.white })]), 4, 0)
    expect(c.up).toBe(FACE.pink)
    expect(c.down).toBe(FACE.white)
  })

  test('can give each tile its own side', () => {
    const to = (i: number) => (i % 2 ? FACE.ink : FACE.pink)
    const s = cells([wave(90, { to })])
    expect(cellAt(s, 1, 0).up).toBe(FACE.ink)
    expect(cellAt(s, 2, 0).up).toBe(FACE.pink)
  })
})

test('the same moment gives the same field', () => {
  const s = cells([wave(8)], { bumps: [{ x: 2, z: 2, radius: 3, height: 0.4 }] })
  for (let i = -9; i < 9; i++) expect(cellAt(s, i, 3)).toEqual(cellAt(s, i, 3))
})

test('lies flat where it is asked to', () => {
  const s = cells([], { calm: [[0, 0, 8]] })
  for (let i = -4; i <= 4; i++) for (let k = -4; k <= 4; k++) expect(Math.abs(cellAt(s, i, k).lift)).toBeLessThan(0.02)
})

describe('the field that is drawn', () => {
  const shot = { at: [0, 0, 0] as [number, number, number], yaw: 0, pitch: 0.4, dist: 16, fov: 25, shift: [0, 0] as [number, number], lens: 0, focus: 0 }
  const read = (f: Field) => {
    const out: { x: number; z: number; half: number }[] = []
    for (const l of [f.near, f.far]) for (let n = 0; n < l.count; n++) out.push({ x: l.data[n * 12]!, z: l.data[n * 12 + 2]!, half: l.data[n * 12 + 4]! })
    return out
  }

  test('covers every cell in view once, and leaves the holes', () => {
    const f = new Field(9000)
    const holes = new Map([[Field.key(2, -1), 0.9], [Field.key(3, -1), 0.9]])
    f.collect(cells([]), shot, 16 / 9, 38, holes)
    const seen = new Map<string, number>()
    for (const t of read(f)) {
      const n = t.half > 0.5 ? [t.x - 0.5, t.x + 0.5] : [t.x]
      for (const x of n) seen.set(`${x},${t.z}`, (seen.get(`${x},${t.z}`) ?? 0) + 1)
    }
    for (const [cell, n] of seen) expect(n, cell).toBe(1)
    expect(seen.has('2,-1')).toBe(false)
    expect(seen.has('3,-1')).toBe(false)
    for (const [i, k] of [[0, 0], [1, -1], [4, -1], [-3, 2], [0, -12]]) expect(seen.has(`${i},${k}`)).toBe(true)
  })

  test('stays within its size', () => {
    const f = new Field(500)
    f.collect(cells([]), { ...shot, fov: 60 }, 2.4, 60, new Map())
    expect(f.near.count + f.far.count).toBeLessThanOrEqual(500)
  })
})
