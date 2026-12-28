import { describe, expect, test } from 'vitest'
import { clockAt, scrollFor, spoken } from '../src/page/scroll'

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
