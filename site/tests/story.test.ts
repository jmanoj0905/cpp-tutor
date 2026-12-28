import { readFileSync } from 'node:fs'
import { describe, expect, test } from 'vitest'
import { bezier } from '../src/gl/math'
import { type Packed, expand } from '../src/player/trace'
import { eye, project } from '../src/world/camera'
import { landing } from '../src/world/landing'
import { STORY } from '../src/world/memory'
import { LIST } from '../src/world/scenes/list'
import { FACE, type TileSpec, type WorldState } from '../src/world/state'
import { BEATS, type Beat, worldAt } from '../src/world/story'

const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8')
const aspects = [0.46, 0.75, 1.33, 1.6, 2.3]
const at = (beat: Beat, aspect = 1.6, more = 0) => worldAt(BEATS.indexOf(beat) + more, aspect)

/** What a tile shows to the sky. */
const shown = (t: TileSpec) => (Math.cos(t.turn as number) > 0 ? t.top : t.bottom)?.text
const tops = (s: WorldState) => s.tiles.map(shown)
const marked = (s: WorldState, address: string) => s.tiles.find((t) => t.front?.text === address)

test('the page has the beats the world has', () => {
  expect([...html.matchAll(/data-beat="(\w+)"/g)].map((m) => m[1])).toEqual([...BEATS])
})

test('it begins with the picture the film ends on', () => {
  // All that can be seen of it: the undersides are the page's own business.
  const picture = ({ shot, mood, face, waves, bumps, tiles, threads, lit }: WorldState) => ({
    ...{ shot, mood, face, waves, bumps, threads, lit },
    tiles: tiles.map(({ at, turn, half, up, ink, shine, glow, top, front, cell }) => ({ at, turn: Math.abs(turn as number), half, up, ink, shine, glow, top, front, cell })),
  })
  for (const a of aspects) expect(picture(worldAt(0, a))).toEqual(picture(landing(a)))
})

test('the camera never jumps', () => {
  for (const a of aspects) {
    let last = eye(worldAt(0, a).shot)
    for (let u = 0.004; u <= BEATS.length - 1; u += 0.004) {
      const { shot } = worldAt(u, a)
      const now = eye(shot)
      const moved = Math.hypot(now[0] - last[0], now[1] - last[1], now[2] - last[2])
      expect(moved / Math.max(shot.dist, 8), `at ${u.toFixed(3)}, ${a}`).toBeLessThan(0.09)
      expect(now[1], `height at ${u.toFixed(3)}, ${a}`).toBeGreaterThan(1)
      last = now
    }
  }
})

test('the same moment is the same picture', () => {
  expect(worldAt(3.37, 1.6)).toEqual(worldAt(3.37, 1.6))
})

describe('the story of three ints', () => {
  test('an int turned over is its four bytes', () => {
    expect(shown(marked(at('int'), STORY.cells[0])!)).toBe(STORY.bytes)
    expect(shown(marked(at('copy'), STORY.cells[0])!)).toBe('10')
  })

  test('best lands on the int p points at, then on the next but one', () => {
    const copy = at('copy')
    const ends = copy.threads.map((t) => bezier(t.curve, t.to))
    expect(tops(copy)).toEqual(expect.arrayContaining(['p', 'best', ...STORY.values]))
    const cell = marked(copy, STORY.cells[0])!
    for (const e of ends) expect(Math.abs(e[0] - cell.at[0])).toBeLessThan(0.475)
    const moved = at('move').threads.at(-1)!
    const last = marked(at('move'), STORY.cells[2])!
    expect(Math.abs(bezier(moved.curve, 1)[0] - last.at[0])).toBeLessThan(0.475)
  })

  test('writing through best turns the third int over to 90', () => {
    expect(shown(marked(at('move'), STORY.cells[2])!)).toBe('30')
    expect(shown(marked(at('write'), STORY.cells[2])!)).toBe(STORY.last)
    expect(shown(marked(at('write'), STORY.cells[0])!)).toBe('10')
  })

  test('after delete the ints are gone and both pointers are left', () => {
    for (const beat of ['free', 'error'] as const) {
      const s = at(beat)
      expect(s.face).toBe(FACE.ink)
      expect(tops(s).filter(Boolean).sort()).toEqual(['best', 'p'])
      expect(s.threads).toHaveLength(2)
    }
  })
})

test('what a beat is about stays on the screen, whatever its shape', () => {
  const about: [Beat, (s: WorldState) => TileSpec[]][] = [
    ['int', (s) => [marked(s, STORY.cells[0])!]],
    ['copy', (s) => s.tiles],
    ['move', (s) => STORY.cells.map((c) => marked(s, c)!)],
    ['write', (s) => [marked(s, STORY.cells[2])!]],
  ]
  for (const [beat, pick] of about)
    for (const a of aspects)
      for (const more of [-0.15, 0, 0.15]) {
        const s = at(beat, a, more)
        for (const t of pick(s)) {
          const [x, y] = project(s.shot, a, t.at)
          expect(Math.abs(x), `${beat} ${t.front?.text} at ${a}`).toBeLessThan(0.97)
          expect(Math.abs(y), `${beat} ${t.front?.text} at ${a}`).toBeLessThan(0.97)
        }
      }
})

describe('the list', () => {
  const run = expand(JSON.parse(readFileSync(new URL('../src/data/reverse-list.json', import.meta.url), 'utf8')) as Packed)
  /** Node -> the address in its `next`, at a recorded step. */
  const links = (step: number) =>
    run.steps[step]!.heap.map((h) => {
      const [val, next] = h.children![0]!.children!
      return [val!.address, val!.value, next!.address, next!.points === 'null' ? 'null' : next!.at!] as const
    })
  /** The same, read off the picture: whose thread ends on whose first tile. */
  const drawn = (s: WorldState) =>
    LIST.nodes.map((node, n) => {
      const next = marked(s, LIST.next[n]!)!
      const thread = s.threads.find((t) => t.to > t.from && Math.hypot(t.curve[0][0] - next.at[0], t.curve[0][2] - next.at[2]) < 1)
      const [x, , z] = thread ? bezier(thread.curve, 1) : [NaN, 0, NaN]
      const to = LIST.nodes.find((a) => Math.hypot(marked(s, a)!.at[0] - x, marked(s, a)!.at[2] - z) < 0.6)
      return [node, shown(marked(s, node)!), LIST.next[n], to ?? 'null'] as const
    })

  test('stands as recorded, before and after it is turned round', () => {
    for (const a of [1.6, 0.46]) {
      expect(drawn(at('nodes', a))).toEqual(links(14))
      expect(drawn(at('list', a))).toEqual(links(14))
      expect(drawn(at('reverse', a))).toEqual(links(40))
    }
  })

  test('lies in memory at its true distances: a tile is four bytes', () => {
    const s = at('nodes')
    const first = marked(s, LIST.nodes[0]!)!
    LIST.nodes.forEach((n, i) => {
      expect(marked(s, n)!.at[0] - first.at[0]).toBe((Number(n) - Number(LIST.nodes[0])) / 4)
      expect(marked(s, LIST.next[i]!)!.at[0] - 0.5 - marked(s, n)!.at[0]).toBe((Number(LIST.next[i]) - Number(n)) / 4)
    })
  })

  test('says null where a pointer is null', () => {
    const says = (beat: Beat) => LIST.next.map((n) => shown(marked(at(beat), n)!))
    expect(says('list')).toEqual(['next', 'next', 'next', 'null'])
    expect(says('reverse')).toEqual(['null', 'next', 'next', 'next'])
  })
})
