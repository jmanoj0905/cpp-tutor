import { describe, expect, test } from 'vitest'
import { Governor } from '../src/page/governor'

const feed = (g: Governor, ms: number, n: number) => Array.from({ length: n }, () => g.note(ms)).filter(Boolean).length

describe('the resolution', () => {
  test('stays where it is while frames are steady', () => {
    const g = new Governor(1.5, 0.6)
    expect(feed(g, 16.7, 600)).toBe(0)
    expect(g.scale).toBe(1.5)
  })

  test('is not lowered for a hitch', () => {
    const g = new Governor(1.5, 0.6)
    feed(g, 16.7, 60)
    expect(g.note(140)).toBe(false)
    expect(feed(g, 16.7, 60)).toBe(0)
  })

  test('comes down in steps when frames are slow, and no further than it has to', () => {
    const g = new Governor(1.5, 0.6)
    expect(feed(g, 33, 30)).toBe(1)
    const once = g.scale
    expect(once).toBeLessThan(1.5)
    expect(feed(g, 16.7, 300)).toBe(0)
    expect(g.scale).toBe(once)
  })

  test('has a floor, and says so once it is too slow even there', () => {
    const g = new Governor(1.5, 0.6)
    feed(g, 60, 2000)
    expect(g.scale).toBe(0.6)
    expect(g.beaten).toBe(true)
  })
})
