/** Draws less of the picture while the graphics card cannot keep up, and more
 * again once it can. */

/** So many frames are looked at together: one late frame says nothing. */
const FRAMES = 8
/** Later than this is not sixty a second any more, and this is far from it. */
const [LATE, FAR] = [20.5, 40]
const STEP = 0.88
/** Good frames before it tries for more, at first and at most. */
const [SOON, SELDOM] = [90, 1440]

export class Governor {
  /** The share of the picture's width and height that is drawn. */
  part = 1
  /** Too slow even at the floor. */
  beaten = false
  private times: number[] = []
  private rest = 0
  private good = 0
  private wait = SOON
  /** Frames since it last tried for more, and whether that has held. */
  private tried = Infinity
  private held = false
  private stuck = 0

  constructor(private readonly floor: number) {}

  /** Takes the time since the last frame, in milliseconds. */
  note(ms: number): void {
    this.tried++
    // The frames right after a change were begun before it.
    if (this.rest > 0) {
      this.rest--
      return
    }
    this.times.push(ms)
    if (this.times.length < FRAMES) return
    const [much, some] = [FRAMES >> 1, FRAMES - 3]
    this.times.sort((a, b) => a - b)
    const [middle, high] = [this.times[much]!, this.times[some]!]
    this.times = []
    if (high <= LATE) {
      this.good += FRAMES
      this.stuck = 0
      if (this.part < 1 && this.good >= this.wait) this.more()
      return
    }
    this.good = 0
    if (this.part <= this.floor) {
      this.beaten = ++this.stuck > 5
      return
    }
    // It was not ready for more: it is asked less often.
    if (this.tried < SOON) this.wait = Math.min(this.wait * 2, SELDOM)
    this.held = false
    this.part = Math.max(this.floor, this.part * (middle > FAR ? 0.75 : STEP))
    this.rest = 3
  }

  private more(): void {
    if (this.held) this.wait = Math.max(SOON, this.wait / 2)
    this.part = Math.min(1, this.part / STEP)
    this.good = 0
    this.tried = 0
    this.held = true
    this.rest = 3
  }
}
