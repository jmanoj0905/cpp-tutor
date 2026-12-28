/** The film's sound, from the same states as its pictures. */

import { FILM } from '../film/cues'
import { filmState, tipAt } from '../film/timeline'
import { project } from '../world/camera'
import { CUTS, type Cut } from '../world/landing'
import { Ear } from './ear'
import { Voices, pitch, windAt } from './voices'

const STEP = 1 / 240
/** The camera slips through the dot. */
const THROUGH = 1.86
/** The arrow touches the first cell, just before its thread is all there. */
const TOUCH = FILM.landed - 0.04

export async function filmTrack(cut: Cut = 'wide', rate = 48000): Promise<AudioBuffer> {
  const ctx = new OfflineAudioContext(2, Math.round(FILM.seconds * rate), rate)
  const v = new Voices(ctx)
  const ear = new Ear()
  let speed = 0
  for (let i = 0; i * STEP <= FILM.join; i++) {
    const t = i * STEP
    const { heard, moved } = ear.hear(filmState(t, cut))
    for (const h of heard) if (h.kind !== 'lands') v.play(h, t, STEP)
    speed += (moved / STEP - speed) * 0.08
    if (i % 6 === 0) v.wind(t, windAt(speed), 0.03)
  }

  // The semicolon: a key, pressed all the way down.
  v.tile(FILM.typed, 0.34, 0.12, 5, 0.14)
  v.thud(FILM.typed, 0.2, 190, 95, 0.09)
  // Through the dot, and the ground is a long way down.
  v.thud(THROUGH - 0.05, 0.34, 118, 31, 0.8)
  v.day('dark', THROUGH, 0.6, 0.12)

  // The thread sings as it flies, and is on its note when it lands.
  const line: { t: number; hz: number; loud: number; pan: number }[] = []
  for (let t = 4.74; t <= FILM.landed + 0.3; t += 1 / 60) {
    const s = filmState(t, cut)
    const tip = tipAt(t, cut)
    if (!tip || !s.threads[0]) continue
    const { to } = s.threads[0]
    line.push({ t, hz: pitch(0) * (pitch(10) / pitch(0)) ** to, loud: Math.sin(Math.PI * Math.min(1, to * 0.94 + 0.03)) ** 1.5, pan: project(s.shot, CUTS[cut].aspect, tip)[0] })
  }
  v.glide(line, 0.06)
  v.thud(TOUCH, 0.24)
  v.tile(TOUCH, 0.1, 0.1, 1.5)
  v.note(TOUCH, pitch(10), 0.13, 0.1, 2.2)
  v.note(TOUCH + 0.012, pitch(5), 0.1, 0, 2.6)

  // The light comes on. The page's own chord goes on from here.
  v.day('pink', 6.9, 0.75, 0.16)
  v.out.gain.setValueAtTime(1, FILM.words)
  v.out.gain.linearRampToValueAtTime(0, FILM.join - 0.05)
  return ctx.startRendering()
}
