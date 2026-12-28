/** A run recorded by cpp-tutor, as `tools/record.mjs` writes it. */

export interface Cell {
  /** The same variable or element keeps its id through the run. */
  id: number
  name: string
  kind: 'scalar' | 'reference' | 'struct' | 'array' | 'container'
  type: string
  address: string
  /** Empty for a pointer and while nothing was stored. */
  value: string
  state?: 'unset' | 'destroyed'
  container?: 'vector' | 'string'
  param?: true
  /** A C++ reference: read as words, not as an address. */
  reference?: true
  points?: 'cell' | 'null' | 'unnamed' | 'freed'
  /** The address a pointer holds. */
  at?: string
  /** The cell at that address, when `points` is `cell`. */
  target?: number
  /** The step that freed what it points at. */
  freed?: number
  /** What an unnamed target holds, such as `"horse"`. */
  detail?: string
  children?: Cell[]
}

export interface Frame {
  id: number
  /** `search(nums, target)` */
  label: string
  cells: Cell[]
}

/** Variables that point into an array: `mid` at place 3. */
export interface Mark {
  array: number
  first: [string, number][]
  second: [string, number][]
  /** The entry of a table that the line reads or writes. */
  cell?: [number, number]
}

export interface Step {
  /** The line that runs next, or the one that went wrong. */
  line: number
  event: 'line' | 'call' | 'return' | 'error'
  /** Everything printed so far. */
  out: string
  /** `main` first, the running function last. */
  frames: Frame[]
  heap: Cell[]
  marks: Mark[]
}

export interface Call {
  /** Index of the caller in `calls`, or -1. */
  parent: number
  /** `fib(4)` */
  label: string
  /** `fib(4) → 3` */
  done: string
  /** The steps it lives through, counted from 0. `exit` is the last. */
  enter: number
  exit: number
}

export interface Table {
  /** The cell that holds it. */
  id: number
  dims: [number, number]
  /** `[step from 0, [row, column]]`, in order. */
  writes: [number, [number, number]][]
  /** `"2,3"` -> the entries it was worked out from. */
  from: Record<string, [number, number][]>
}

export interface MemoryError {
  title: string
  detail: string
  address: string
  size: number
  meaning: string
  why: string
  stopped: string
}

export interface Recording {
  id: string
  title: string
  about: string
  source: string
  steps: Step[]
  calls: Call[]
  table?: Table
  error?: MemoryError
}

type PackedCell = Omit<Cell, 'children'> & { children?: number[] }

/** Equal cells of different steps are stored once. */
export interface Packed extends Omit<Recording, 'steps'> {
  output: string
  cells: PackedCell[]
  frames: { id: number; label: string; cells: number[] }[]
  steps: { line: number; event: Step['event']; out: number; frames: number[]; heap: number[]; marks?: Mark[] }[]
}

/** A cell that did not change from one step to the next is the same object. */
export function expand(p: Packed): Recording {
  // Children come before their parents.
  const cells: Cell[] = []
  for (const c of p.cells) {
    const { children, ...rest } = c
    cells.push(children ? { ...rest, children: children.map((i) => cells[i]!) } : rest)
  }
  const frames = p.frames.map((f) => ({ ...f, cells: f.cells.map((i) => cells[i]!) }))
  const { output, cells: _, frames: __, steps, ...rest } = p
  return {
    ...rest,
    steps: steps.map((s) => ({
      line: s.line,
      event: s.event,
      out: output.slice(0, s.out),
      frames: s.frames.map((i) => frames[i]!),
      heap: s.heap.map((i) => cells[i]!),
      marks: s.marks ?? [],
    })),
  }
}

/** `c` and everything inside it, outermost first. */
export function walk(c: Cell, f: (c: Cell) => void): void {
  f(c)
  c.children?.forEach((x) => walk(x, f))
}
