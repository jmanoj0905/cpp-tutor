/** Scrolling moves a clock. It is at `n` while beat `n` is in place. */

/** How far the page is scrolled when a beat is in place, and until when: one
 * that is longer than the screen goes by first. */
export type Rest = readonly [from: number, to: number]

export function clockAt(rests: readonly Rest[], y: number): number {
  const last = rests.length - 1
  let i = 0
  while (i < last && y >= rests[i + 1]![0]) i++
  const to = rests[i]![1]
  if (y <= to || i === last) return i
  return i + (y - to) / (rests[i + 1]![0] - to)
}

export function scrollFor(rests: readonly Rest[], u: number): number {
  const i = Math.min(Math.floor(u), rests.length - 1)
  const [from, to] = rests[i]!
  return u > i && i < rests.length - 1 ? to + (rests[i + 1]![0] - to) * (u - i) : from
}

/** Where a page is scrolled to that was at `y`, now that its beats rest at `to`
 * and not at `from`: between the same two, as far along. */
export function moved(from: readonly Rest[], to: readonly Rest[], y: number): number {
  const [a, b] = [[0, ...from.flat()], [0, ...to.flat()]]
  let i = 1
  while (i < a.length - 1 && y > a[i]!) i++
  const [here, next] = [a[i - 1]!, a[i]!]
  const [start, end] = [b[i - 1]!, b[i]!]
  if (y >= next) return end + y - next
  return start + ((y - here) / (next - here)) * (end - start)
}

/** Whether the words of beat `i` of `n` are up. They come once they are nearly
 * in place, later on a phone, where they pass over the picture. On a wide
 * screen some have to be `late`, for something that is in their way. */
export function spoken(i: number, u: number, n: number, tall: boolean, late = 0): boolean {
  const d = u - i
  return (d > (tall ? -0.24 : late - 0.3) || i === 0) && (d < (tall ? 0.26 : 0.36) || i === n - 1)
}

/** Where each beat rests: in the middle of the time it is held. What is higher
 * than the screen goes by first. */
export function measure(beats: readonly HTMLElement[], screen: number): Rest[] {
  return beats.map((b) => {
    const [top, held] = [b.offsetTop, (b.firstElementChild as HTMLElement).offsetHeight]
    const [over, wait] = [held - screen, (b.offsetHeight - held) / 2]
    return over > 1 ? [top, top + over + wait] : [top + wait, top + wait]
  })
}
