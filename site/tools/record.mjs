// Records the site's programs with cpp-tutor and writes src/data/*.json.
// Needs Docker, the recorder image and Rust. Run it after changing a program:
//   node tools/record.mjs
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'

const site = new URL('..', import.meta.url).pathname
const examples = `${site}../crates/app/assets/examples`
const target = process.env.CARGO_TARGET_DIR ?? `${homedir()}/.cache/cpp-tutor/target`

const PROGRAMS = [
  { id: 'story', file: `${site}programs/story.cpp`, title: 'Pointers', about: 'The program from the film. It reads memory it has given back.' },
  { id: 'binary-search', file: `${examples}/binary-search.cpp`, title: 'Binary search', about: 'Halving a sorted vector to find 23, then failing to find 7.' },
  { id: 'reverse-list', file: `${examples}/reverse-list.cpp`, title: 'Reverse a list', about: 'Four nodes on the heap. Each arrow is turned round in one pass.' },
  { id: 'recursion', file: `${examples}/recursion.cpp`, title: 'Recursion', about: 'fib(4), with every call it makes.' },
  { id: 'edit-distance', file: `${examples}/edit-distance.cpp`, title: 'Edit distance', about: 'The fewest changes that turn horse into ros, one table entry at a time.' },
]

const env = { ...process.env, CARGO_TARGET_DIR: target }
execFileSync('cargo', ['build', '--release', '--locked', '--manifest-path', `${site}tools/steps/Cargo.toml`], { env, stdio: 'inherit' })

const EVENTS = { StepLine: 'line', Call: 'call', Return: 'return', Exception: 'error' }
const shortType = (t) =>
  t
    .replace(/std::__cxx11::basic_string<char.*?> ?>/g, 'string')
    .replace(/std::/g, '')
    .replace(/, allocator<(?:[^<>]|<(?:[^<>]|<[^<>]*>)*>)*>/g, '')
    .replace(/ +>/g, '>')

for (const { id, file, title, about } of PROGRAMS) {
  const raw = JSON.parse(execFileSync(`${target}/release/steps`, [file], { maxBuffer: 1 << 28, env }))

  const numbers = new Map()
  const number = (name) => numbers.get(name) ?? (numbers.set(name, numbers.size), numbers.size - 1)
  const table = () => {
    const seen = new Map()
    const list = []
    return {
      list,
      add(x) {
        const key = JSON.stringify(x)
        if (!seen.has(key)) seen.set(key, list.push(x) - 1)
        return seen.get(key)
      },
    }
  }
  const cells = table()
  const frames = table()

  const cell = (c) => {
    const o = { id: number(c.id), name: c.name, kind: c.kind, type: shortType(c.type ?? ''), address: c.address ?? '', value: c.value ?? '' }
    if (o.value === '<UNINITIALIZED>') Object.assign(o, { value: '', state: 'unset' })
    if (o.value === '<DESTROYED>') Object.assign(o, { value: '', state: 'destroyed' })
    if (c.container) o.container = c.container
    if (c.param) o.param = true
    if (c.reference) o.reference = true
    if (c.points) {
      if (!['cell', 'null', 'unnamed', 'freed'].includes(c.points)) throw new Error(`${id}: ${c.name} points at ${c.points}`)
      o.points = c.points
      o.at = c.at ?? '0x0'
      o.value = ''
      if (c.target) o.target = number(c.target)
      if (c.freed) o.freed = c.freed
      if (c.detail) o.detail = c.detail
    }
    if (c.kind === 'container' || c.kind === 'array' || c.kind === 'struct') o.value = shortType(o.value)
    if (c.children) o.children = c.children.map(cell)
    return cells.add(o)
  }
  // Declared further down: not there yet, as in the app.
  const there = (c) => c.value !== '<UNALLOCATED>'

  const steps = raw.steps.map((s) => {
    if (s.globals.length) throw new Error(`${id} has globals`)
    const o = {
      line: s.line,
      event: EVENTS[s.event],
      out: s.out.length,
      frames: s.frames.map((f) =>
        frames.add({ id: number(f.id), label: `${f.name.replace(/\(.*/, '')}(${f.params.join(', ')})`, cells: f.cells.filter(there).map(cell) }),
      ),
      heap: s.heap.map(cell),
    }
    const marks = s.marks
      .filter((m) => m.first.length || m.second.length || m.cell)
      .map((m) => ({ array: number(m.array), first: m.first, second: m.second, ...(m.cell && { cell: m.cell }) }))
    if (marks.length) o.marks = marks
    return o
  })

  const packed = {
    id,
    title,
    about,
    source: raw.source.trimEnd(),
    output: raw.steps.at(-1).out,
    calls: raw.calls.map((c) => ({ parent: c.parent ?? -1, label: c.label, done: c.done, enter: c.enter, exit: c.exit ?? raw.steps.length - 1 })),
  }
  const error = raw.steps.find((s) => s.error)?.error
  if (error) packed.error = error
  const dp = raw.tables.find((t) => t.dims.length === 2)
  if (dp) packed.table = { id: number(dp.id), dims: dp.dims, writes: dp.writes, from: dp.from }
  Object.assign(packed, { cells: cells.list, frames: frames.list, steps })

  const text = JSON.stringify(packed)
  writeFileSync(`${site}src/data/${id}.json`, text + '\n')
  console.log(`${id}: ${steps.length} steps, ${cells.list.length} cells, ${(text.length / 1024).toFixed(0)} KB`)
}
