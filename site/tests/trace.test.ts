import { readFileSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
import { describe, expect, test } from 'vitest'
import { type Cell, type Recording, expand, walk } from '../src/player/trace'

const IDS = ['story', 'binary-search', 'reverse-list', 'recursion', 'edit-distance'] as const
const file = (id: string) => new URL(`../src/data/${id}.json`, import.meta.url)
const load = (id: string): Recording => expand(JSON.parse(readFileSync(file(id), 'utf8')))

const all = (r: Recording, step: number): Cell[] => {
  const s = r.steps[step - 1]!
  const out: Cell[] = []
  for (const c of [...s.frames.flatMap((f) => f.cells), ...s.heap]) walk(c, (x) => out.push(x))
  return out
}

describe.each(IDS)('%s', (id) => {
  const r = load(id)

  test('is small', () => {
    expect(gzipSync(readFileSync(file(id))).length).toBeLessThan(40_000)
  })

  test('every line is a line of the program', () => {
    const lines = r.source.split('\n').length
    for (const s of r.steps) {
      expect(s.line).toBeGreaterThan(0)
      expect(s.line).toBeLessThanOrEqual(lines)
    }
  })

  test('every arrow ends on a cell that is there', () => {
    r.steps.forEach((_, i) => {
      const cells = all(r, i + 1)
      const there = new Set(cells.map((c) => c.id))
      for (const c of cells) {
        if (c.points === 'cell') expect(there.has(c.target!), `step ${i + 1} ${c.name}`).toBe(true)
        else expect(c.target).toBeUndefined()
      }
    })
  })

  test('shows no engine words', () => {
    r.steps.forEach((_, i) => {
      for (const c of all(r, i + 1)) {
        expect(`${c.value} ${c.type}`).not.toMatch(/std::|allocator|<UN|<DEST|->/)
      }
    })
  })

  test('a cell that did not change is the same object', () => {
    const [a, b] = [r.steps[r.steps.length - 3]!, r.steps[r.steps.length - 2]!]
    const before = new Map(a.frames.flatMap((f) => f.cells).map((c) => [c.id, c]))
    let same = 0
    for (const c of b.frames.flatMap((f) => f.cells)) if (before.get(c.id) === c) same++
    if (id !== 'edit-distance') expect(same).toBeGreaterThan(0)
  })

  test('the output only grows', () => {
    r.steps.slice(1).forEach((s, i) => expect(s.out.startsWith(r.steps[i]!.out)).toBe(true))
  })
})

test('story: the cells, the change to 90, then the invalid read', () => {
  const r = load('story')
  expect(r.steps).toHaveLength(11)
  const block = r.steps[9]!.heap[0]!
  expect(block.children!.map((c) => [c.address, c.value])).toEqual([
    ['0x4e53080', '10'],
    ['0x4e53084', '20'],
    ['0x4e53088', '90'],
  ])
  const last = r.steps[10]!
  expect(last).toMatchObject({ line: 17, event: 'error', heap: [] })
  expect(last.frames[0]!.cells.map((c) => [c.name, c.points, c.at, c.freed])).toEqual([
    ['p', 'freed', '0x4e53080', 11],
    ['best', 'freed', '0x4e53088', 11],
  ])
  expect(r.error).toMatchObject({ title: 'Invalid read', address: '0x4e53088', size: 4 })
})

test('recursion: nine calls of fib, and fib(4) gives 3', () => {
  const r = load('recursion')
  expect(r.calls.filter((c) => c.label.startsWith('fib('))).toHaveLength(9)
  expect(r.calls[1]).toMatchObject({ label: 'fib(4)', done: 'fib(4) → 3', parent: 0 })
  expect(r.steps.at(-1)!.out).toBe('fib(4) = 3\n')
})

test('edit distance: horse to ros takes 3', () => {
  const r = load('edit-distance')
  const t = r.table!
  expect(t.dims).toEqual([6, 4])
  expect(t.from['5,3']).toEqual([
    [4, 3],
    [5, 2],
    [4, 2],
  ])
  const step = t.writes.at(-1)![0] + 1
  const dp = all(r, step).find((c) => c.id === t.id)!
  expect(dp.children!.map((row) => row.children!.map((c) => +c.value))).toEqual([
    [0, 1, 2, 3],
    [1, 1, 2, 3],
    [2, 2, 1, 2],
    [3, 2, 2, 2],
    [4, 3, 3, 2],
    [5, 4, 4, 3],
  ])
})

test('reverse list: four nodes, 80 bytes apart, end up the other way round', () => {
  const r = load('reverse-list')
  const nodes = r.steps[23]!.heap.map((h) => h.children![0]!)
  expect(nodes.map((n) => parseInt(n.address, 16) - parseInt(nodes[0]!.address, 16))).toEqual([0, 80, 160, 240])
  const last = r.steps[39]!.heap.map((h) => h.children![0]!)
  const next = new Map(last.map((n) => [n.id, n.children![1]!.target]))
  const order: string[] = []
  for (let id: number | undefined = last[3]!.id; id !== undefined; id = next.get(id)) {
    order.push(last.find((n) => n.id === id)!.children![0]!.value)
  }
  expect(order).toEqual(['4', '3', '2', '1'])
})
