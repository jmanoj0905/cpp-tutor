/** Draws fewer pixels when the graphics card cannot keep up. */

const FRAMES = 20
/** Slower than this is not sixty a second any more. */
const SLOW = 20.5
const STEP = 0.8

export class Governor {
  private times: number[] = []
  private rest = 0
  /** Too slow even at the floor. */
  beaten = false

  constructor(
    /** Pixels drawn for each CSS pixel, in each direction. */
    public scale: number,
    private readonly floor: number,
  ) {}

  /** Takes the time since the last frame. True when `scale` changed. */
  note(ms: number): boolean {
    // The first frames after a change are spent on the change.
    if (this.rest > 0) {
      this.rest--
      return false
    }
    this.times.push(ms)
    if (this.times.length < FRAMES) return false
    // One long frame says nothing. Slow is when a third of them are.
    const slow = this.times.sort((a, b) => a - b)[Math.floor(FRAMES * 0.7)]! > SLOW
    this.times = []
    if (!slow) return false
    if (this.scale <= this.floor) {
      this.beaten = true
      return false
    }
    this.scale = Math.max(this.floor, this.scale * STEP)
    this.rest = 5
    return true
  }
}
