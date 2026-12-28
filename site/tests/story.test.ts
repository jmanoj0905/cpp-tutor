import { readFileSync } from 'node:fs'
import { describe, expect, test } from 'vitest'
import { add, bezier, dot, rotate, sub } from '../src/gl/math'
import { type Cell, type Packed, expand, walk } from '../src/player/trace'
import { eye, ground, project } from '../src/world/camera'
import { facts } from '../src/facts'
import { spoken } from '../src/page/scroll'
import { CUTS, cutFor, landing } from '../src/world/landing'
import { STORY } from '../src/world/memory'
import { dark } from '../src/world/moods'
import { CALLS, stepAt } from '../src/world/scenes/calls'
import { GRIN } from '../src/world/scenes/grin'
import { LIST } from '../src/world/scenes/list'
import { ORDER, TABLE_AT, VALUES, sources } from '../src/world/scenes/table'
import { HANDED_OVER, type Panel } from '../src/world/scenes/window'
import { FACE, type TileSpec, type WorldState } from '../src/world/state'
import { BEATS, type Beat, type Block, worldAt } from '../src/world/story'

const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8')
const recorded = (id: string) => expand(JSON.parse(readFileSync(new URL(`../src/data/${id}.json`, import.meta.url), 'utf8')) as Packed)
const aspects = [0.46, 0.75, 1.33, 1.6, 2.3]
const at = (beat: Beat, aspect = 1.6, more = 0) => worldAt(BEATS.indexOf(beat) + more, aspect)

/** What a tile shows to the sky. */
const shown = (t: TileSpec) => (Math.cos(t.turn as number) > 0 ? t.top : t.bottom)?.text
const tops = (s: WorldState) => s.tiles.map(shown)
const marked = (s: WorldState, address: string) => s.tiles.find((t) => t.front?.text === address)
const callsIn = (s: WorldState) => s.tiles.filter((t) => /^fib/.test((t.top ?? t.front)?.text ?? ''))

test('the page has the beats the world has', () => {
  expect([...html.matchAll(/data-beat="(\w+)"/g)].map((m) => m[1])).toEqual([...BEATS])
})

test("the report on the page is in the app's own words", () => {
  const e = recorded('story').error!
  const report = /<div class="report"[^>]*>([\s\S]*?)<\/div>/.exec(html)![1]!.replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim()
  expect(report).toBe(`${e.title} at ${e.address}, ${e.size} bytes ${e.meaning}`)
})

test('it begins with the picture the film ends on', () => {
  // All that can be seen of it: the undersides are the page's own business.
  const picture = ({ shot, mood, face, waves, bumps, tiles, threads, lit, veil }: WorldState) => ({
    ...{ shot, mood, face, waves, bumps, threads, lit, veil },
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

test('nothing comes or goes while it can be seen', () => {
  const seen = (s: WorldState, a: number, t: TileSpec) => {
    const [x, y, far] = project(s.shot, a, t.at)
    const room = 1 + (t.half![0] * 3) / Math.max(far, 1)
    return far > 0 && Math.abs(x) < room && Math.abs(y) < room
  }
  const place = (t: TileSpec) => t.cell?.join() ?? ''
  const find = (u: number, a: number, at: string) => worldAt(u, a).tiles.find((t) => place(t) === at)
  for (const a of [0.46, 1.6, 2.3]) {
    let before = new Set(worldAt(0, a).tiles.map(place))
    for (let u = 0.005; u <= BEATS.length - 1; u += 0.005) {
      const now = new Set(worldAt(u, a).tiles.map(place))
      for (const at of new Set([...before, ...now])) {
        // One in the air has no place of its own.
        if (!at || before.has(at) === now.has(at) || before.has('') || now.has('')) continue
        let [there, gone] = now.has(at) ? [u, u - 0.005] : [u - 0.005, u]
        for (let i = 0; i < 20; i++) {
          const m = (there + gone) / 2
          if (find(m, a, at)) there = m
          else gone = m
        }
        const t = find(there, a, at)!
        if (seen(worldAt(there, a), a, t)) expect(t.at[1], `${t.top?.text ?? t.bottom?.text} at ${there.toFixed(3)}, ${a}`).toBeLessThan(0.05)
      }
      before = now
    }
  }
})

test('the same moment is the same picture', () => {
  expect(worldAt(3.37, 1.6)).toEqual(worldAt(3.37, 1.6))
})

describe('the air behind the words', () => {
  const words = BEATS.map((_, i): Block => [0.3 + i / 100, 0.5])
  const veil = (u: number, a = 1.6) => worldAt(u, a, undefined, undefined, words).veil!
  test('is thicker while they are up', () => {
    BEATS.forEach((beat, i) => {
      if (!i) return
      const [right, bottom, thick] = veil(i)
      expect([right, bottom], beat).toEqual(words[i])
      expect(thick, beat).toBeGreaterThan(0.4)
    })
  })
  test('comes and goes without a jump', () => {
    let last = veil(0)[2]
    for (let u = 0.01; u <= BEATS.length - 1; u += 0.01) {
      const [right, , thick] = veil(u)
      expect(Math.abs(thick - last), `at ${u.toFixed(2)}`).toBeLessThan(0.08)
      // Where it is changes while it is not there.
      if (right !== veil(u - 0.01)[0]) expect(thick, `at ${u.toFixed(2)}`).toBeLessThan(0.01)
      last = thick
    }
  })
  test('is over the same part of the landing as in the film', () => {
    for (const a of aspects) {
      const cut = CUTS[cutFor(a)]
      const page = landing(a)
      const film = landing(cut.aspect)
      const spot = ground(film.shot, cut.aspect, film.veil![0] * 2 - 1, 1 - film.veil![1] * 2, 0)!
      const [x, y] = project(page.shot, a, spot)
      expect((x + 1) / 2).toBeCloseTo(page.veil![0], 6)
      expect((1 - y) / 2).toBeCloseTo(page.veil![1], 6)
    }
  })
})

describe('the story of three ints', () => {
  test('an int turned over is its four bytes', () => {
    expect(shown(marked(at('int'), STORY.cells[0])!)).toBe(STORY.bytes)
    expect(shown(marked(at('copy'), STORY.cells[0])!)).toBe('10')
  })

  test('one int is all there is until something points at it', () => {
    for (const a of [1.6, 0.46]) {
      const s = at('int', a)
      expect(tops(s)).toEqual([STORY.bytes, '20', '30'])
      expect(s.threads.filter((t) => t.to > 0)).toEqual([])
      // Both are back before the next beat has its words.
      const next = at('copy', a, -0.05)
      expect(tops(next).slice(3)).toEqual(['p', 'best'])
      expect(next.threads.map((t) => t.to)).toEqual([1, 1])
    }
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
    ['nodes', (s) => LIST.nodes.map((n) => marked(s, n)!)],
    ['list', (s) => s.tiles],
    ['reverse', (s) => s.tiles],
    ['calls', callsIn],
    ['made', (s) => s.tiles],
    ['film', (s) => s.tiles.filter((t) => t.front && t.cell)],
    ['maker', (s) => s.tiles],
    ['download', (s) => s.tiles],
    ['table', (s) => s.tiles.filter((t) => t.cell && Math.hypot(t.cell[0] - TABLE_AT[0], t.cell[1] - TABLE_AT[1]) < 9)],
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

test('the pointer that is read through is whole, and so is the way to where it points', () => {
  // As far down as the words and the report reach on a laptop.
  const words = BEATS.map((): Block => [0.46, 0.56])
  for (const a of [1.12, 1.33, 1.6, 2.3]) {
    const s = worldAt(BEATS.indexOf('error'), a, undefined, undefined, words)
    const best = s.tiles.find((t) => t.top?.text === 'best')!
    const [w, h, d] = best.half!
    for (const [dx, dy, dz] of [[-w, h, d], [-w, h, -d], [w, h, d], [-w, -h, d]] as const) {
      const [x, y] = project(s.shot, a, [best.at[0] + dx, best.at[1] + dy, best.at[2] + dz])
      expect(Math.abs(x), `its edge at ${a}`).toBeLessThan(1)
      expect((1 - y) / 2, `its edge at ${a}`).toBeGreaterThan(0.56)
    }
    for (const t of s.threads)
      for (let k = 0; k <= 20; k++) {
        const [x, y] = project(s.shot, a, bezier(t.curve, k / 20))
        // The report is 24 % of a wide screen, and more of a narrower one.
        if (x > -1 && (x + 1) / 2 < 0.46 / Math.max(a, 1)) expect((1 - y) / 2, `a thread at ${a}`).toBeGreaterThan(0.56)
      }
  }
})

test('what a beat is about makes room for its words', () => {
  // A small phone, where they take up two thirds of the screen.
  const words = BEATS.map((): Block => [0.94, 0.66])
  for (const beat of ['list', 'calls', 'table', 'made', 'maker', 'download'] as const) {
    const s = worldAt(BEATS.indexOf(beat), 0.68, undefined, undefined, words)
    for (const t of beat === 'calls' ? callsIn(s) : s.tiles) {
      const [x, y] = project(s.shot, 0.68, t.at)
      expect((1 - y) / 2, `${beat} ${t.front?.text}`).toBeGreaterThan(0.64)
      expect(Math.max(Math.abs(x), -y), `${beat} ${t.front?.text}`).toBeLessThan(0.97)
    }
  }
  // Both pointers are whole below the report, and so is the place they point at.
  const under = worldAt(BEATS.indexOf('error'), 0.56, undefined, undefined, BEATS.map((): Block => [0.94, 0.58]))
  for (const t of under.tiles) {
    // Of the ints only the holes are left, level with the ground.
    if (!t.top && t.cell?.[0] !== 3) continue
    const [x, y] = project(under.shot, 0.56, t.top ? [t.at[0], t.at[1] + t.half![1], t.at[2] - t.half![2]] : [t.at[0], 0, t.at[2]])
    expect([(1 - y) / 2 > 0.58, y > -0.97, Math.abs(x) < 0.97], t.top?.text ?? 'the hole').toEqual([true, true, true])
  }
  // The threads that come in from the side pass below them too.
  const low = BEATS.map((): Block => [0.4, 0.46])
  const write = worldAt(BEATS.indexOf('write'), 2.16, undefined, undefined, low)
  for (const t of write.threads)
    for (let k = 0; k <= 20; k++) {
      const [x, y] = project(write.shot, 2.16, bezier(t.curve, k / 20))
      if (Math.abs(x) < 1 && (x + 1) / 2 < 0.42) expect((1 - y) / 2).toBeGreaterThan(0.45)
    }
  // The landing is where the film ends, whatever the words do.
  expect(worldAt(0, 0.68, undefined, undefined, words).shot).toEqual(worldAt(0, 0.68).shot)
})

describe('the list', () => {
  const run = recorded('reverse-list')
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

describe('the calls of fib(4)', () => {
  const run = recorded('recursion')
  // main is the first call there is, and not drawn.
  const calls = run.calls.slice(1)
  /** The state of every call at a step: a tile says it in its colour, or in
   * the value it has turned over to. */
  const told = (step: number) => {
    const alive = calls.filter((c) => c.enter <= step && step <= c.exit)
    return calls.filter((c) => c.enter <= step).map((c) => [c.label, c.exit < step ? c.done.split(' → ')[1] : c === alive.at(-1) ? 'runs' : 'waits'])
  }
  const drawn = (s: WorldState) =>
    callsIn(s).map((t) => {
      const label = t.top!.text
      if (Math.cos(t.turn as number) < 0) return [label, t.bottom!.text]
      // Porcelain is as blue as it is red. Yellow is not.
      return [label, t.up[2] < t.up[0] * 0.5 ? 'runs' : 'waits']
    })

  test('are the calls that were recorded', () => {
    expect(CALLS.map((c) => ({ label: `fib(${c.n})`, parent: c.parent + 1, enter: c.enter, exit: c.exit, done: `fib(${c.n}) → ${c.gives}` }))).toEqual(calls)
  })

  test('stand as they did at the step it has come to', () => {
    for (const a of [1.6, 0.46]) {
      expect(drawn(at('calls', a))).toEqual(told(stepAt(BEATS.indexOf('calls'))))
      const over = drawn(at('calls', a, 0.45))
      expect(over).toEqual(calls.map((c) => c.done.split(' → ')))
      expect(over[0]).toEqual(['fib(4)', '3'])
    }
    // At the beat itself one runs, some wait and some are done.
    expect(new Set(told(stepAt(BEATS.indexOf('calls'))).map((c) => c[1]))).toEqual(new Set(['runs', 'waits', '1', '0', '2']))
  })

  test('hang on the call that made them', () => {
    for (const a of [1.6, 0.46]) {
      const s = at('calls', a, 0.45)
      const all = callsIn(s)
      const inside = (t: TileSpec, x: number, z: number) => Math.abs(x - t.at[0]) <= t.half![0] && Math.abs(z - t.at[2]) <= t.half![2]
      const links = s.threads
        .filter((t) => all.some((c) => inside(c, t.curve[0][0], t.curve[0][2])))
        .map((t) => [t.curve[0], bezier(t.curve, 1)].map(([x, , z]) => all.findIndex((c) => inside(c, x!, z!))))
      expect(links).toEqual(CALLS.flatMap((c, i) => (c.parent < 0 ? [] : [[c.parent, i]])))
    }
  })
})

describe('the table of horse and ros', () => {
  const run = recorded('edit-distance')
  const table = run.table!
  const entry = (s: WorldState, [i, j]: readonly [number, number]) => s.tiles.find((t) => t.cell?.[0] === TABLE_AT[0] + j && t.cell[1] === TABLE_AT[1] + i)!
  const high = (t: TileSpec) => t.at[1] + t.half![1]

  test('is the one that was recorded', () => {
    expect(ORDER).toEqual(table.writes.map((w) => w[1]))
    for (const [i, j] of ORDER) expect(new Set(sources(i, j).map(String)), `${i},${j}`).toEqual(new Set(table.from[`${i},${j}`]!.map(String)))
    let last: Cell | undefined
    for (const f of run.steps[table.writes.at(-1)![0]]!.frames) for (const c of f.cells) walk(c, (x) => (last = x.id === table.id ? x : last))
    expect(VALUES.map((row) => row.map(String))).toEqual(last!.children!.map((row) => row.children!.map((x) => x.value)))
  })

  test('stands as high as its values', () => {
    for (const a of [1.6, 0.46]) {
      const s = at('table', a)
      const heights = new Map<number, number>()
      VALUES.forEach((row, i) =>
        row.forEach((v, j) => {
          const t = entry(s, [i, j])
          expect(shown(t)).toBe(String(v))
          if (heights.has(v)) expect(high(t)).toBeCloseTo(heights.get(v)!)
          heights.set(v, high(t))
        }),
      )
      const [...sorted] = [...heights].sort((x, y) => x[0] - y[0]).map((x) => x[1])
      sorted.slice(1).forEach((h, i) => expect(h - sorted[i]!).toBeCloseTo(sorted[1]! - sorted[0]!))
    }
  })

  test('marks the last entry, and those it was worked out from', () => {
    const s = at('table')
    const colour = ([r, g, b]: readonly number[]) => (b! > r! * 2 ? 'blue' : b! < r! * 0.5 && g! > 0.3 ? 'yellow' : '')
    const marked = (c: string) => VALUES.flatMap((row, i) => row.flatMap((_, j) => (colour(entry(s, [i, j]).up) === c ? [`${i},${j}`] : [])))
    expect(marked('yellow')).toEqual(['5,3'])
    expect(new Set(marked('blue'))).toEqual(new Set(table.from['5,3']!.map(String)))
  })
})

describe("the app's window", () => {
  /** 1 while its front faces the camera, -1 while its back does. */
  const facing = (s: WorldState) => Math.sign(dot(rotate(s.slab!.turn, [0, 0, 1]), sub(eye(s.shot), s.slab!.at)))
  /** Where the corners of that side are on the screen, from the upper left. */
  const corners = (s: WorldState, a: number) => {
    const { at, turn, half } = s.slab!
    const side = facing(s)
    return [[-1, 1], [1, 1], [1, -1], [-1, -1]].map(([x, y]) => {
      const p = add(at, rotate(turn, [x! * half[0], y! * side * half[1], side * half[2]]))
      const [px, py, far] = project(s.shot, a, p)
      return { x: (px + 1) / 2, y: (1 - py) / 2, far, high: p[1] }
    })
  }
  const outline = ([l, t, r, b]: Panel) => [[l, t], [r, t], [r, b], [l, b]]

  test('faces you, whole, at its beat', () => {
    for (const a of aspects) {
      const s = at('window', a)
      const c = corners(s, a)
      for (const { x, y, far } of c) {
        expect(far).toBeGreaterThan(1)
        expect(x).toBeGreaterThan(0)
        expect(x).toBeLessThan(1)
        expect(y).toBeGreaterThan(0.2)
        expect(y).toBeLessThan(1)
      }
      expect(c[0]!.x).toBeLessThan(c[1]!.x)
      expect(c[0]!.y).toBeLessThan(c[3]!.y)
    }
  })

  test('ends exactly where the player of the page is', () => {
    // On a phone it leaves with the scrolling instead.
    for (const a of [1.12, 1.33, 1.6, 2.3])
      for (const panel of [[0.08, 0.2, 0.92, 0.96], [0.2, 0.5, 0.7, 1.4]] as Panel[])
        for (const u of [HANDED_OVER, 12.95]) {
          const s = worldAt(u, a, undefined, panel)
          const c = corners(s, a)
          outline(panel).forEach(([x, y], i) => {
            expect(c[i]!.x).toBeCloseTo(x!, 3)
            expect(c[i]!.y).toBeCloseTo(y!, 3)
          })
          // Above the field, not in it, as far as it can be seen.
          for (const { y, high } of c) if (y <= 1) expect(high).toBeGreaterThan(1)
          expect(facing(s) > 0 ? s.slab!.front : s.slab!.back).toBe('story')
        }
  })

  test('is below the words over the player when they come', () => {
    const late = +/data-beat="try"[^>]*data-late="([\d.]+)"/.exec(html)![1]!
    const words = (u: number) => spoken(BEATS.indexOf('try'), u, BEATS.length, false, late)
    expect(words(HANDED_OVER)).toBe(true)
    for (const a of [1.12, 1.33, 1.6, 2.3])
      for (let u = 12.5; u < HANDED_OVER; u += 0.005) {
        if (!words(u)) continue
        // The player comes up with the page, and the words end a little above it.
        const top = 0.2 + (13 - u) * 1.325
        const s = worldAt(u, a, undefined, [0.08, top, 0.92, top + 0.76])
        for (const { y } of corners(s, a).slice(0, 2)) expect(y, `at ${u.toFixed(3)}, ${a}`).toBeGreaterThan(top - 0.024)
      }
  })

  test('shows one picture at a time, and never swaps one that can be seen', () => {
    let last: { front: string; back: string } | null = null
    for (let u = 11.6; u < HANDED_OVER; u += 0.002) {
      const s = worldAt(u, 1.6, undefined, [0.08, 0.2, 0.92, 0.96])
      if (!s.slab) continue
      const { front, back } = s.slab
      if (last && last.front !== front) expect(facing(s), `at ${u.toFixed(3)}`).toBe(-1)
      if (last && last.back !== back) expect(facing(s), `at ${u.toFixed(3)}`).toBe(1)
      last = { front, back }
    }
  })
})

describe('the end of the page', () => {
  /** What each thread goes from and to, by what the tiles say. */
  const links = (s: WorldState) =>
    s.threads.map((t) =>
      [t.curve[0], bezier(t.curve, t.to)].map(([x, , z]) =>
        shown(s.tiles.find((c) => Math.abs(x - c.at[0]) <= c.half![0] + 0.05 && Math.abs(z - c.at[2]) <= c.half![2] + 0.05)!),
      ),
    )

  test('the recorder feeds the engine, and the engine the app', () => {
    for (const a of [1.6, 0.46]) expect(links(at('made', a))).toEqual([['recorder', 'engine'], ['engine', 'app']])
  })

  test('the film is shown with what is in the film', () => {
    const s = at('film')
    expect(links(s)).toEqual([['p', STORY.values[0]]])
    expect(tops(s)).toEqual(expect.arrayContaining(['p', ...STORY.values]))
    expect(s.face).toBe(FACE.ink)
  })

  test('light is pink again: red was for the memory that is gone', () => {
    expect(at('error').mood.thread[0]).toBeGreaterThan(at('error').mood.thread[2] * 5)
    for (const beat of ['made', 'film', 'maker'] as const) expect(at(beat).mood.thread).toEqual(dark.thread)
  })

  test('its maker is where the last pointer leads', () => {
    expect(links(at('maker'))).toEqual([['maker', facts.maker.name]])
  })

  test('the last ink tiles are the logo', () => {
    const path = /<path\s+d="([^"]+)"/.exec(html)![1]!
    expect(path).toContain('M808 428.2A324 324 0 1 1 216 428.2L351.2 488.4A176 176 0 1 0 672.8 488.4Z')
    // Inside one of the two pluses, or in the open ring of the smile.
    const plus = (x: number, y: number, left: number) =>
      (Math.abs(x - left) < 44 && Math.abs(y - 224) < 120) || (Math.abs(x - left) < 120 && Math.abs(y - 224) < 44)
    const smile = (x: number, y: number) => {
      const [dx, dy] = [x - 512, y - 560]
      const r = Math.hypot(dx, dy)
      return r > 176 && r < 324 && dy > -Math.abs(dx) * (131.8 / 296) - 1
    }
    const inside = (x: number, y: number) => plus(x, y, 352) || plus(x, y, 672) || smile(x, y)
    for (const [x, y] of GRIN) expect(inside(x, y), `${x}, ${y}`).toBe(true)
    // Nothing is left out: the tiles cover what the logo covers.
    let area = 0
    for (let x = 2; x < 1024; x += 4) for (let y = 2; y < 1024; y += 4) if (inside(x, y)) area += 16
    expect((GRIN.length * 1600) / area).toBeGreaterThan(0.93)
    expect((GRIN.length * 1600) / area).toBeLessThan(1.07)
    for (const a of [1.6, 0.46]) {
      const s = at('download', a)
      expect(s.tiles).toHaveLength(GRIN.length)
      // Upright, dark, and on the screen as they are in the logo.
      const on = s.tiles.map((t) => project(s.shot, a, t.at))
      const [k, l] = [on[0]!, on.at(-1)!]
      const size = (l[1] - k[1]) / (GRIN.at(-1)![1] - GRIN[0]![1])
      on.forEach((p, i) => expect(p[1]).toBeCloseTo(k[1] + (GRIN[i]![1] - GRIN[0]![1]) * size, 1))
      for (const t of s.tiles) expect(Math.max(...t.up)).toBeLessThan(0.05)
    }
    expect(at('maker').tiles).toHaveLength(2)
  })
})
