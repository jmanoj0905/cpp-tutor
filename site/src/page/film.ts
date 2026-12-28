/** Plays the film, with its captions, and says how it is getting on. */

import { FILM, captions } from '../film/cues'
import type { Signal } from './boot'

/** The film is made in two shapes. The same rule is in styles/page.css, and
 * in `cutFor` of world/landing.ts. */
export const TALL = '(max-aspect-ratio: 1099/1000)'
const url = (name: string) => `${import.meta.env.BASE_URL}film/${name}`

async function source(cut: string): Promise<string> {
  const [width, height] = cut === 'tall' ? [1080, 1920] : [1920, 1080]
  // AV1 is smaller, but only worth it where a chip decodes it.
  const video = { contentType: 'video/mp4; codecs="av01.0.09M.08"', width, height, bitrate: 3e6, framerate: 60 }
  const info = await navigator.mediaCapabilities?.decodingInfo({ type: 'file', video }).catch(() => null)
  return url(info?.supported && info.powerEfficient ? `${cut}-av1.mp4` : `${cut}.mp4`)
}

export class Film {
  private timer = 0
  private frame = 0
  private last = 0

  constructor(
    private readonly video: HTMLVideoElement,
    private readonly caption: HTMLElement,
    private readonly tell: (s: Signal) => void,
    /** Called as the page's own words are due. */
    private readonly words: () => void,
  ) {}

  /** How far it is, for the sound. */
  get at(): number {
    return this.video.currentTime
  }

  /** Whether it is heard. Turning it on takes a click. */
  set loud(on: boolean) {
    this.video.muted = !on
  }

  async play(): Promise<void> {
    const { video } = this
    this.watch()
    if (!video.src) {
      const cut = matchMedia(TALL).matches ? 'tall' : 'wide'
      video.poster = url(`${cut}.webp`)
      video.src = await source(cut)
    }
    video.preload = 'auto'
    video.volume = 1
    video.currentTime = 0
    try {
      await video.play()
    } catch {
      // Low power mode, or a browser that wants a click first.
      this.tell({ type: 'refused' })
    }
  }

  /** Fades out, and stands on its last picture. */
  leave(): void {
    const { video } = this
    clearInterval(this.timer)
    this.say('')
    const from = performance.now()
    const fade = () => {
      const left = 1 - (performance.now() - from) / 260
      if (video.muted || left <= 0) return video.pause()
      video.volume = left
      this.frame = requestAnimationFrame(fade)
    }
    cancelAnimationFrame(this.frame)
    fade()
  }

  private watch(): void {
    clearInterval(this.timer)
    this.last = performance.now()
    this.timer = window.setInterval(() => {
      const now = performance.now()
      // Nothing plays in a tab that nobody sees.
      if (!document.hidden) this.tell({ type: 'tick', at: this.at, dt: Math.min((now - this.last) / 1000, 0.5) })
      this.last = now
    }, 250)
    const look = () => {
      this.frame = requestAnimationFrame(look)
      const t = this.at
      this.say(captions.find((c) => t >= c.from && t < c.to)?.code ?? '')
      if (t >= FILM.words) this.words()
      if (t >= FILM.join || this.video.ended) this.tell({ type: 'ended' })
    }
    cancelAnimationFrame(this.frame)
    look()
  }

  private say(code: string): void {
    const { caption } = this
    caption.classList.toggle('on', !!code)
    // The old line fades with its words in it.
    if (code && caption.textContent !== code) caption.textContent = code
  }
}
