import { describe, expect, test } from 'vitest'
import { Governor } from '../src/page/governor'

const feed = (g: Governor, ms: number, n: number) => {
  for (let i = 0; i < n; i++) g.note(ms)
}
/** Frames of a card that keeps up below `limit`, and how many of them are late. */
const drive = (g: Governor, limit: number, n: number) => {
  let late = 0
  for (let i = 0; i < n; i++) {
    const slow = g.part > limit
    if (slow) late++
    g.note(slow ? 33.3 : 16.7)
  }
  return late
}

describe('how much of the picture is drawn', () => {
  test('all of it while frames are steady', () => {
    const g = new Governor(0.4)
    feed(g, 16.7, 600)
    expect(g.part).toBe(1)
  })

  test('all of it after a hitch', () => {
    const g = new Governor(0.4)
    feed(g, 16.7, 60)
    g.note(140)
    feed(g, 16.7, 60)
    expect(g.part).toBe(1)
  })

  test('less when frames are late, soon and in small steps', () => {
    const g = new Governor(0.4)
    feed(g, 33.3, 16)
    expect(g.part).toBeLessThan(1)
    expect(g.part).toBeGreaterThan(0.8)
  })

  test('a card that manages most of it settles there, with few late frames', () => {
    const g = new Governor(0.4)
    expect(drive(g, 0.7, 2400)).toBeLessThan(120)
    expect(g.part).toBeGreaterThan(0.55)
  })

  test('it comes back once there is less to do', () => {
    const g = new Governor(0.4)
    drive(g, 0.7, 200)
    expect(g.part).toBeLessThan(0.71)
    feed(g, 16.7, 900)
    expect(g.part).toBe(1)
  })

  test('each time in vain it waits longer', () => {
    const g = new Governor(0.4)
    drive(g, 0.95, 1200)
    expect(drive(g, 0.95, 1200)).toBeLessThan(26)
  })

  test('it has a floor, and says so once it is too slow even there', () => {
    const g = new Governor(0.4)
    feed(g, 60, 90)
    expect(g.beaten).toBe(false)
    feed(g, 60, 2000)
    expect(g.part).toBe(0.4)
    expect(g.beaten).toBe(true)
  })
})
