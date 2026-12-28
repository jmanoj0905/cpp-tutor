/** Scrolling moves a clock. It is at `n` when beat `n` is in the middle. */

/** `centres`: how far the page is scrolled when each beat is in the middle. */
export function clockAt(centres: readonly number[], y: number): number {
  const last = centres.length - 1
  if (y <= centres[0]!) return 0
  if (y >= centres[last]!) return last
  let i = 0
  while (y > centres[i + 1]!) i++
  return i + (y - centres[i]!) / (centres[i + 1]! - centres[i]!)
}

export function scrollFor(centres: readonly number[], u: number): number {
  const i = Math.min(Math.floor(u), centres.length - 2)
  return centres.length < 2 ? centres[0]! : centres[i]! + (centres[i + 1]! - centres[i]!) * (u - i)
}

/** Whether the words of beat `i` of `n` are up. They come once they are nearly
 * in place, later on a phone, where they pass over the picture. */
export function spoken(i: number, u: number, n: number, tall: boolean): boolean {
  const d = u - i
  return (d > (tall ? -0.24 : -0.3) || i === 0) && (d < (tall ? 0.26 : 0.36) || i === n - 1)
}

/** Where each beat is in the page. A beat's first child stays in view while
 * the beat goes by. */
export function measure(beats: readonly HTMLElement[]): number[] {
  return beats.map((b) => {
    const held = b.firstElementChild as HTMLElement
    return b.offsetTop + (b.offsetHeight - held.offsetHeight) / 2
  })
}
