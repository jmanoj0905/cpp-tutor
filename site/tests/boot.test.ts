import { describe, expect, test } from 'vitest'
import { type Boot, PATIENCE, type Signal, next, opening, screen } from '../src/page/boot'

const run = (b: Boot, ...signals: Signal[]) => signals.reduce(next, b)
const film = opening({ still: false, seen: false, elsewhere: false })
const tick = (at: number, dt = 0.25): Signal => ({ type: 'tick', at, dt })
const wait = (seconds: number, at = 0): Signal[] => Array.from({ length: seconds * 4 }, () => tick(at))

describe('how the page opens', () => {
  test('with the film, once a visit and only at the top', () => {
    expect(film.phase).toBe('film')
    expect(opening({ still: false, seen: true, elsewhere: false }).phase).toBe('page')
    expect(opening({ still: false, seen: false, elsewhere: true }).phase).toBe('page')
  })

  test('without film or live world when nothing should move', () => {
    const b = opening({ still: true, seen: false, elsewhere: false })
    expect([b.phase, b.world]).toEqual(['page', 'none'])
    expect(screen(b)).toBe('pictures')
  })

  test.each(['skip', 'refused', 'ended'] as const)('%s leads to the page', (type) => {
    expect(run(film, { type }).phase).toBe('page')
  })

  test('a film that does not start gives way', () => {
    expect(run(film, ...wait(PATIENCE - 0.25)).phase).toBe('film')
    expect(run(film, ...wait(PATIENCE)).phase).toBe('page')
  })

  test('a film that stops for want of data gives way, one that goes on does not', () => {
    const half = run(film, ...Array.from({ length: 20 }, (_, i) => tick(i * 0.25)))
    expect(half.phase).toBe('film')
    expect(run(half, ...wait(PATIENCE, 4.75)).phase).toBe('page')
    const again = run(half, ...wait(PATIENCE - 1, 4.75), tick(5))
    expect(run(again, ...wait(PATIENCE - 1, 5)).phase).toBe('film')
  })

  test('the film stays on its last picture until the live world can take over', () => {
    const over = run(film, tick(10), { type: 'ended' })
    expect(screen(over)).toBe('film')
    expect(screen(run(over, { type: 'ready' }))).toBe('world')
  })

  test('its last picture is the landing, and goes when the visitor goes on', () => {
    const over = run(film, tick(10), { type: 'ended' }, { type: 'away' })
    expect(screen(over)).toBe('pictures')
    expect(screen(run(over, { type: 'ready' }))).toBe('world')
    // Nothing to do with a film that still plays, or a world that is there.
    expect(run(film, { type: 'away' })).toBe(film)
    const there = run(film, { type: 'ready' }, { type: 'ended' }, { type: 'away' })
    expect([there.phase, screen(there)]).toEqual(['page', 'world'])
  })

  test('whoever skips sees the landing at once', () => {
    expect(screen(run(film, { type: 'skip' }))).toBe('pictures')
    expect(screen(run(film, { type: 'ready' }, { type: 'skip' }))).toBe('world')
    expect(screen(run(film, { type: 'skip' }, { type: 'ready' }))).toBe('world')
  })

  test('losing the graphics card ends in pictures, from anywhere', () => {
    for (const before of [film, run(film, { type: 'skip' }), run(film, { type: 'ready' }, { type: 'ended' })]) {
      const b = run(before, { type: 'lost' }, { type: 'ended' })
      expect([b.phase, screen(b)]).toEqual(['page', 'pictures'])
    }
  })

  test('every signal in every state is safe, and the page stays the page', () => {
    const all: Signal[] = [tick(3), { type: 'skip' }, { type: 'refused' }, { type: 'ended' }, { type: 'away' }, { type: 'ready' }, { type: 'lost' }]
    for (const a of all)
      for (const b of all)
        for (const c of all) {
          const page = run(film, { type: 'skip' }, a, b, c)
          expect(page.phase).toBe('page')
        }
  })

  test('the film can be asked for again', () => {
    const b = run(film, { type: 'ready' }, { type: 'ended' }, { type: 'replay' })
    expect([b.phase, screen(b), b.waited]).toEqual(['film', 'film', 0])
    expect(run(b, { type: 'ended' }).phase).toBe('page')
  })
})
