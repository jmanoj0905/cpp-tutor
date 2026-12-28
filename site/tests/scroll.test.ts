import { describe, expect, test } from 'vitest'
import { clockAt, scrollFor, spoken } from '../src/page/scroll'

const centres = [0, 900, 2100, 2500]

describe('the clock that scrolling moves', () => {
  test('says which beat is in the middle', () => {
    centres.forEach((c, i) => expect(clockAt(centres, c)).toBe(i))
    expect(clockAt(centres, 450)).toBeCloseTo(0.5)
    expect(clockAt(centres, 1200)).toBeCloseTo(1.25)
  })

  test('stops at both ends', () => {
    expect(clockAt(centres, -200)).toBe(0)
    expect(clockAt(centres, 99999)).toBe(3)
    expect(clockAt([0], 50)).toBe(0)
  })

  test('never runs backwards', () => {
    let last = -1
    for (let y = -50; y < 2700; y += 7) {
      const u = clockAt(centres, y)
      expect(u).toBeGreaterThanOrEqual(last)
      last = u
    }
  })

  test('can be turned round', () => {
    for (const u of [0, 0.3, 1, 1.9, 3]) expect(clockAt(centres, scrollFor(centres, u))).toBeCloseTo(u, 9)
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
