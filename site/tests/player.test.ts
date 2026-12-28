import { readFileSync } from 'node:fs'
import { test, expect } from 'vitest'
import { memory, tree, output } from '../src/player/views'
import { expand } from '../src/player/trace'
import {
  scene,
  describeCell,
  chains,
  route,
  acceptsKeys,
} from '../src/player/model'

const recordings = [
  'story',
  'binary-search',
  'reverse-list',
  'recursion',
  'edit-distance',
].map((id) =>
  expand(
    JSON.parse(
      readFileSync(
        new URL('../src/data/' + id + '.json', import.meta.url),
        'utf8',
      ),
    ),
  ),
)
test('every scene names its values and resolves links', () => {
  for (const r of recordings)
    r.steps.forEach((s, i) => {
      const m = scene(r, i)
      const html = memory(m)
      expect(html + tree(m) + output(m) + m.speech).not.toContain('undefined')
      expect(m.speech).not.toContain('is now refers')
      if (!i) expect(m.changed.size).toBe(0)
      for (const c of m.cells.values()) {
        expect(describeCell(c, m.cells)).not.toContain('undefined')
        if (c.points === 'cell') {
          expect(html).toContain(`data-id="${c.target}"`)
          if (s.frames.some((f) => f.cells.includes(c)))
            expect(html).toContain(`data-pointer="${c.id}"`)
        }
      }
      if (r.id === 'reverse-list')
        expect(chains(s.heap).flat()).toHaveLength(s.heap.length)
    })
})
test('only changed children and the previous line are announced', () => {
  const m = scene(recordings[0], 9)
  expect([...m.changed]).toEqual([6])
  expect(m.speech).toBe('Step 10 of 11. Line 13 ran. p[2] is now 90.')
  expect(scene(recordings[3], 2).ran).toBeUndefined()
  expect(
    describeCell(recordings[0].steps[10].frames[0].cells[1], m.cells),
  ).toBe('0x4e53088 freed at step 11')
})
test('chains follow next even with shuffled blocks', () => {
  const r = recordings[2]
  expect(chains(r.steps[23].heap).length).toBe(2)
  expect(
    chains([...r.steps[39].heap].reverse())[0].map((n) => n.children![0].value),
  ).toEqual(['4', '3', '2', '1'])
})
test('routes separate incoming arrows and turn at right angles', () => {
  const a = route(10, 20, 80, 60, 30, 0),
    b = route(10, 30, 80, 60, 30, 1)
  expect(a.at(-1)).not.toEqual(b.at(-1))
  for (const [i, [x, y]] of a.entries())
    if (i) expect(x === a[i - 1][0] || y === a[i - 1][1]).toBe(true)
})
test('keyboard focus and visible height', () => {
  expect(acceptsKeys('outside', 1)).toBe(false)
  expect(acceptsKeys('inside', 0)).toBe(true)
  expect(acceptsKeys('page', 0.59)).toBe(false)
  expect(acceptsKeys('page', 0.6)).toBe(true)
})
test('an array is headed the way the app does it', () => {
  const m = scene(recordings[0], 9)
  expect(describeCell(m.s.heap[0], m.cells)).toBe('int[], 3 items')
})
