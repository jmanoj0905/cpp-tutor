import { describe, expect, test } from 'vitest'
import { clockAt, measure, moved, scrollFor, spoken } from '../src/page/scroll'

/** Where each beat rests: the third is longer than the screen. */
const rests = [[0, 0], [900, 900], [2100, 2500], [3100, 3100]] as const

describe('the clock that scrolling moves', () => {
  test('says which beat is in place', () => {
    rests.forEach(([from, to], i) => {
      expect(clockAt(rests, from)).toBe(i)
      expect(clockAt(rests, to)).toBe(i)
    })
    expect(clockAt(rests, 450)).toBeCloseTo(0.5)
    expect(clockAt(rests, 1200)).toBeCloseTo(1.25)
  })

  test('stands still while a long beat goes by', () => {
    expect(clockAt(rests, 2300)).toBe(2)
    expect(clockAt(rests, 2800)).toBeCloseTo(2.5)
  })

  test('stops at both ends', () => {
    expect(clockAt(rests, -200)).toBe(0)
    expect(clockAt(rests, 99999)).toBe(3)
    expect(clockAt([[0, 0]], 50)).toBe(0)
  })

  test('never runs backwards', () => {
    let last = -1
    for (let y = -50; y < 3300; y += 7) {
      const u = clockAt(rests, y)
      expect(u).toBeGreaterThanOrEqual(last)
      last = u
    }
  })

  test('can be turned round, to where a beat begins', () => {
    for (const u of [0, 0.3, 1, 1.9, 2, 2.4, 3]) expect(clockAt(rests, scrollFor(rests, u))).toBeCloseTo(u, 9)
    expect(scrollFor(rests, 2)).toBe(2100)
  })
})

describe('the place on the page, when a window changes or a phone is turned', () => {
  const now = [[0, 0], [500, 500], [1200, 1200], [1700, 2700]] as const
  test('is the same between the same two beats', () => {
    rests.forEach(([from], i) => expect(moved(rests, now, from)).toBe(now[i]![0]))
    expect(moved(rests, now, 450)).toBe(250)
    expect(moved(rests, now, 2800)).toBe(1450)
    for (let y = 0; y < 3100; y += 13) {
      const u = clockAt(rests, y)
      expect(clockAt(now, moved(rests, now, y))).toBeCloseTo(u, 9)
    }
  })
  test('is the same part of a beat that is longer than the screen', () => {
    const other = [[0, 0], [500, 500], [1200, 2000], [2300, 2300]] as const
    expect(moved(rests, other, 2200)).toBe(1400)
    // One that is no longer longer than the screen, and one that is now.
    expect(moved(rests, now, 2300)).toBe(1200)
    expect(moved(now, rests, 1200)).toBe(2100)
  })
  test('is the top at the top, before the first beat rests', () => {
    const [a, b] = [[[290, 290], [1700, 1700]], [[130, 130], [800, 800]]] as const
    expect([0, 145, 290].map((y) => moved(a, b, y))).toEqual([0, 65, 130])
    // Past the last there is only the end of the page.
    expect(moved(a, b, 1750)).toBe(850)
  })
})

describe('which words are up', () => {
  test('one block at a time, and none half way between two', () => {
    for (let u = 0; u <= 16; u += 0.01) {
      const up = Array.from({ length: 17 }, (_, i) => i).filter((i) => spoken(i, u, 17, false))
      expect(up.length).toBeLessThanOrEqual(1)
      if (Math.abs(u - Math.round(u)) < 0.2) expect(up).toEqual([Math.round(u)])
    }
  })

  test('the first and the last stay to the ends of the page', () => {
    expect(spoken(0, 0, 17, true)).toBe(true)
    expect(spoken(16, 16, 17, true)).toBe(true)
  })
})

describe('where the beats rest', () => {
  const beat = (offsetTop: number, offsetHeight: number, held: number) =>
    ({ offsetTop, offsetHeight, firstElementChild: { offsetHeight: held } }) as unknown as HTMLElement
  test('in the middle of the time they are held', () => {
    expect(measure([beat(0, 1650, 1000), beat(1650, 1650, 1000)], 1000)).toEqual([[325, 325], [1975, 1975]])
    // A phone whose toolbar is away has more screen than the words were given.
    expect(measure([beat(0, 1650, 1000)], 1080)).toEqual([[325, 325]])
  })
  test('for as long as it takes to read words that are higher than the screen', () => {
    expect(measure([beat(1000, 1950, 1300)], 1000)).toEqual([[1000, 1625]])
  })
  test('all the while a section goes by that nothing holds', () => {
    expect(measure([beat(1000, 2400, 2400)], 1000)).toEqual([[1000, 2400]])
    expect(measure([beat(1000, 1000, 1000)], 1000)).toEqual([[1000, 1000]])
  })
})
