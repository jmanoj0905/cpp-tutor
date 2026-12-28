/** The blocks of words: each comes up when its beat is in place. */

import { spoken } from './scroll'

/** Numbers everything in a block in the order it is read, headings word by
 * word, so that the style sheet can bring it up piece by piece. */
export function prepare(words: HTMLElement): void {
  let n = 0
  const number = (e: HTMLElement) => e.style.setProperty('--n', String(n++))
  const parts = [...words.children] as HTMLElement[]
  for (const e of parts.filter((e) => e.matches('.line'))) number(e)
  for (const e of parts) {
    if (e.matches('.line')) continue
    if (!e.matches('h1, h2')) {
      number(e)
      n++
      continue
    }
    e.setAttribute('aria-label', e.textContent!.trim().replace(/\s+/g, ' '))
    // A link to the chapter takes the reader here.
    e.tabIndex = -1
    const lines = e.innerHTML.split(/<br ?\/?>/)
    e.replaceChildren(
      ...lines.flatMap((line, l) => [
        ...(l ? [document.createElement('br')] : []),
        ...line
          .trim()
          .split(/\s+/)
          .flatMap((word) => {
            const w = document.createElement('span')
            w.className = 'w'
            w.innerHTML = word
            number(w)
            return [w, ' ']
          }),
      ]),
    )
  }
}

export class Words {
  private up = -1
  constructor(private readonly beats: readonly HTMLElement[]) {
    for (const b of beats) prepare(b.querySelector<HTMLElement>('.words')!)
  }
  /** `u`: the clock, or null while the film has the screen. */
  show(u: number | null, tall: boolean): void {
    const up = u === null ? -1 : this.beats.findIndex((_, i) => spoken(i, u, this.beats.length, tall))
    if (up === this.up) return
    this.beats[this.up]?.classList.remove('up')
    this.beats[up]?.classList.add('up')
    this.up = up
  }
}
