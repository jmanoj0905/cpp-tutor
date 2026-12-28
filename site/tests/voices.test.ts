import { describe, expect, it } from 'vitest'
import { FILM } from '../src/film/cues'
import { CHORDS, clack, degreeOf, hush, pitch, room } from '../src/sound/voices'

const RATE = 48000
const loudest = (a: Float32Array, from = 0, to = a.length) => a.subarray(from, to).reduce((m, x) => Math.max(m, Math.abs(x)), 0)

describe('what the sounds are made of', () => {
  it('a tile is short, never clips and ends in silence', () => {
    for (let seed = 0; seed < 8; seed++) {
      const c = clack(RATE, seed)
      expect(c.length / RATE).toBeLessThan(0.2)
      expect(loudest(c)).toBeLessThanOrEqual(1)
      expect(loudest(c)).toBeGreaterThan(0.6)
      expect(Math.abs(c[0]!)).toBeLessThan(0.05)
      expect(loudest(c, c.length - 200)).toBeLessThan(0.002)
    }
  })
  it('no two tiles sound the same', () => {
    expect([...clack(RATE, 1).subarray(0, 400)]).not.toEqual([...clack(RATE, 2).subarray(0, 400)])
    expect([...clack(RATE, 1).subarray(0, 400)]).toEqual([...clack(RATE, 1).subarray(0, 400)])
  })
  it('the room fades away on both sides, and differs between them', () => {
    const [l, r] = room(RATE, 2)
    expect(l.length).toBe(RATE * 2)
    expect(loudest(l, RATE * 1.9)).toBeLessThan(loudest(l, 0, RATE * 0.2) * 0.02)
    expect([...l.subarray(5000, 5010)]).not.toEqual([...r.subarray(5000, 5010)])
  })
  it('the wind can go round without a click', () => {
    const n = hush(RATE, 1)
    const step = Math.abs(n[0]! - n.at(-1)!)
    let most = 0
    for (let i = 1; i < n.length; i++) most = Math.max(most, Math.abs(n[i]! - n[i - 1]!))
    expect(step).toBeLessThanOrEqual(most)
    expect(loudest(n)).toBeLessThanOrEqual(1)
  })
  it('a number is a note, a larger one a higher note', () => {
    const film = ['10', '20', '30', '90'].map((t) => pitch(degreeOf(t)))
    const table = ['0', '1', '2', '3', '4', '5'].map((t) => pitch(degreeOf(t)))
    for (const notes of [film, table]) for (let i = 1; i < notes.length; i++) expect(notes[i]!).toBeGreaterThan(notes[i - 1]!)
    for (const n of [...film, ...table, pitch(degreeOf('next')), pitch(degreeOf('Manoj J'))]) {
      expect(n).toBeGreaterThan(200)
      expect(n).toBeLessThan(2000)
    }
  })
  it('each time of day has a chord of its own', () => {
    expect(Object.keys(CHORDS)).toEqual(['pink', 'dark', 'white'])
    for (const c of Object.values(CHORDS)) for (const [hz, loud] of c) {
      expect(hz).toBeGreaterThan(50)
      expect(loud).toBeLessThan(0.5)
    }
  })
  it('the film ends in time for the page to go on', () => {
    expect(FILM.join).toBeLessThan(FILM.seconds)
  })
})
