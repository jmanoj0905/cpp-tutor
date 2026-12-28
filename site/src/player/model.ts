import { walk, type Cell, type Recording, type Step } from './trace'

export function describeCell(c: Cell, cells: Map<number, Cell>) {
  if (c.state) return c.state === 'unset' ? 'not set yet' : 'destroyed'
  if (c.points === 'freed') return `${c.at} freed at step ${c.freed}`
  if (c.points === 'null') return '0x0 null'
  if (c.reference)
    return c.points === 'unnamed'
      ? 'refers to an unnamed string'
      : `refers to ${cells.get(c.target!)!.name} in main()`
  if (c.at) return c.at
  if (c.children) {
    const n = c.children.length
    if (c.children[0]?.children && c.container)
      return `${n} rows, ${c.children[0].children.length} columns`
    if (c.container || c.kind === 'array')
      return `${c.container ? c.type : `${c.children[0]?.type}[]`}, ${n} items`
  }
  return c.value
}

function index(s?: Step) {
  const cells = new Map<number, Cell>()
  if (s)
    for (const c of [...s.frames.flatMap((f) => f.cells), ...s.heap])
      walk(c, (x) => cells.set(x.id, x))
  return cells
}

export function scene(r: Recording, i: number) {
  const s = r.steps[i],
    prev = r.steps[i - 1],
    cells = index(s),
    before = index(prev)
  const changed = new Set<number>()
  for (const c of cells.values())
    if (prev && !c.children && !c.state && before.get(c.id) !== c)
      changed.add(c.id)
  const ran =
    prev && prev.frames.at(-1)?.id === s.frames.at(-1)?.id
      ? prev.line
      : undefined
  const count = `Step ${i + 1} of ${r.steps.length}`
  let speech = count + '.'
  if (s.event === 'error') speech += ` ${r.error?.title} on line ${s.line}.`
  else {
    speech += ran ? ` Line ${ran} ran.` : ` Line ${s.line} is next.`
    const c = cells.get(changed.values().next().value!)
    if (c) {
      let name = c.name
      if (name.startsWith('[')) {
        const parent = [...cells.values()].find((x) => x.children?.includes(c))
        if (parent?.kind === 'array') name = 'p' + name
        else if (parent)
          name = (parent.name.startsWith('[') ? 'dp' : '') + parent.name + name
      }
      speech += ` ${name}${c.reference ? '' : ' is now'} ${describeCell(c, cells)}.`
    }
  }
  const write = r.table?.writes.find(([step]) => step === i)?.[1]
  const from = new Set(write ? r.table?.from[String(write)]?.map(String) : [])
  const heapNote = s.heap.length
    ? ''
    : s.frames.some((f) => f.cells.some((c) => c.container))
      ? 'Heap data is shown inside its containers'
      : r.steps.slice(0, i).some((x) => x.heap.length)
        ? 'Everything on the heap was freed'
        : 'Nothing on the heap yet'
  return { r, i, s, ran, cells, changed, speech, count, from, heapNote }
}
export type Scene = ReturnType<typeof scene>

export function chains(heap: Cell[]) {
  const nodes = heap.map((h) => h.children![0])
  const next = (n: Cell) => n.children![1].target
  const incoming = new Set(nodes.map(next))
  const unseen = new Map(nodes.map((n) => [n.id, n]))
  const rows: Cell[][] = []
  for (const head of [...nodes.filter((n) => !incoming.has(n.id)), ...nodes]) {
    const row: Cell[] = []
    let n = unseen.get(head.id)
    while (n) {
      row.push(n)
      unseen.delete(n.id)
      n = unseen.get(next(n)!)
    }
    if (row.length) rows.push(row)
  }
  return rows
}

export function route(
  x: number,
  y: number,
  tx: number,
  ty: number,
  gutter: number,
  lane: number,
) {
  const bend = gutter + lane * 5,
    end = tx + lane * 6,
    track = ty - 8 - lane * 5
  return [
    [x, y],
    [bend, y],
    [bend, track],
    [end, track],
    [end, ty],
  ]
}

export function acceptsKeys(
  focus: 'inside' | 'outside' | 'page',
  fraction: number,
) {
  return focus === 'inside' || (focus === 'page' && fraction >= 0.6)
}
