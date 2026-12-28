import '../styles/player.css'
import type { Recording } from './trace'
import { acceptsKeys, scene, type Scene } from './model'
import { source, memory, tree, output } from './views'
import { arrows } from './arrows'

type Position = { id: string; step: number }
export interface Player {
  open(id: string, step?: number): void
  readonly current: Position
  destroy(): void
}

let serial = 0
export function mountPlayer(
  root: HTMLElement,
  load: () => Promise<Recording[]>,
  options: Partial<Position> & { onChange?(at: Position): void } = {},
): Player {
  const prefix = 'player' + serial++
  const win = document.createElement('div')
  win.className = 'player'
  root.append(win)
  win.innerHTML = `<header><b>cpp-tutor</b><div role="tablist" aria-label="Program"></div></header>
 <div class="work" role="tabpanel" id="${prefix}program">
 <div class="about"></div><div class="panes">
 <div class="left"><div class="code" role="region" aria-label="Source code" tabindex="0"></div>
 <div class="controls"><label><input type="range" min="1" aria-label="Step"><span></span></label>
 <div><button>First</button><button>← Back</button><button>Step →</button><button>Last</button></div></div></div>
 <div class="right"><div class="result"></div><div role="tablist" aria-label="View"></div>
 <div id="${prefix}view" class="view" role="tabpanel" tabindex="0"><div class="paper"><div class="content"></div><svg aria-hidden="true"></svg></div></div></div>
 </div></div><span class="sr" aria-live="polite" aria-atomic="true"></span>`
  const get = <T extends Element = HTMLElement>(selector: string) =>
    win.querySelector<T>(selector)!
  const code = get('.code'),
    view = get('.view'),
    paper = get('.paper'),
    content = get('.content')
  const slider = get<HTMLInputElement>('input'),
    buttons = [...win.querySelectorAll('.controls button')]
  const connect = arrows(get<SVGSVGElement>('svg'))
  let runs: Recording[] = [],
    at = { id: options.id ?? 'story', step: options.step ?? 1 },
    disposed = false
  let model: Scene | undefined,
    mode = 0
  function tabs(name: string, titles: string[], select: (i: number) => void) {
    const list = get(
      name === 'view' ? '.right [role=tablist]' : 'header [role=tablist]',
    )
    const items = titles.map((title, i) => {
      const b = document.createElement('button')
      b.textContent = title
      b.id = prefix + name + i
      b.setAttribute('role', 'tab')
      b.setAttribute('aria-controls', prefix + name)
      b.onclick = () => select(i)
      b.onkeydown = (e) => {
        const j = (
          {
            ArrowLeft: i - 1,
            ArrowRight: i + 1,
            Home: 0,
            End: titles.length - 1,
          } as Record<string, number>
        )[e.key]
        if (j == null) return
        e.preventDefault()
        e.stopPropagation()
        const next = (j + titles.length) % titles.length
        items[next].focus({ preventScroll: true })
        select(next)
      }
      list.append(b)
      return b
    })
    return (i: number) => {
      items.forEach((item, j) => {
        item.tabIndex = i === j ? 0 : -1
        item.setAttribute('aria-selected', String(i === j))
      })
      get('#' + prefix + name).setAttribute('aria-labelledby', items[i].id)
      const b = items[i]
      const left =
        b.getBoundingClientRect().left - list.getBoundingClientRect().left
      list.scrollLeft +=
        left < 0 ? left : Math.max(0, left + b.offsetWidth - list.clientWidth)
    }
  }
  let programTabs: (i: number) => void
  const viewTabs = tabs('view', ['Memory', 'Call Tree'], (i) => {
    if (!model || mode === i) return
    mode = i
    renderView(model, true)
  })
  function layout() {
    if (!model || !win.offsetWidth) return
    const line = code.children[model.s.line - 1] as HTMLElement
    const y = line.offsetTop - code.scrollTop
    if (y < 2 || y + line.offsetHeight + 2 > code.clientHeight)
      code.scrollTop =
        line.offsetTop - (code.clientHeight - line.offsetHeight) / 2
    programTabs(runs.indexOf(model.r))
    if (!mode) {
      connect(paper, model)
      const active = content.querySelector('td.active')
      if (active) {
        const a = active.getBoundingClientRect(),
          b = view.getBoundingClientRect()
        if (a.bottom > b.bottom || a.top < b.top)
          view.scrollTop += a.bottom - b.bottom + 12
      }
    }
  }
  function renderView(m: Scene, reset: boolean) {
    viewTabs(mode)
    content.innerHTML = mode ? tree(m) : memory(m)
    get('svg').style.display = mode ? 'none' : ''
    if (reset) {
      view.scrollTop = 0
      view.scrollLeft = 0
    }
    layout()
  }
  function open(id: string, step = 1) {
    if (disposed) return
    if (!runs.length) {
      at = { id, step }
      return
    }
    const r = runs.find((x) => x.id === id) ?? runs[0]
    step = Math.min(r.steps.length, Math.max(1, Math.trunc(step) || 1))
    if (model?.r === r && at.step === step) return
    const reset = model?.r !== r
    at = { id: r.id, step }
    const m = (model = scene(r, step - 1))
    if (reset) {
      mode = Number(r.id === 'recursion')
      get('.about').textContent = r.about
      code.innerHTML = source(r.source)
      code.scrollTop = code.scrollLeft = 0
      slider.max = String(r.steps.length)
    }
    for (const line of code.querySelectorAll('.marked')) {
      line.className = 'line'
      line.lastElementChild!.textContent = ''
    }
    function flag(n: number, tag: string) {
      const line = code.children[n - 1]
      line.className = 'line marked ' + tag
      line.lastElementChild!.textContent = tag
    }
    if (m.ran) flag(m.ran, 'ran')
    flag(m.s.line, m.s.event === 'error' ? 'error' : 'next')
    slider.value = String(step)
    slider.setAttribute('aria-valuetext', m.count)
    get('.controls span').textContent = m.count
    buttons.forEach((b, j) =>
      b.setAttribute(
        'aria-disabled',
        String(j < 2 ? step === 1 : step === r.steps.length),
      ),
    )
    get('.result').innerHTML = output(m)
    get('[aria-live]').textContent = m.speech
    renderView(m, reset)
    options.onChange?.({ ...at })
  }
  const move = (j: number) =>
    open(at.id, [1, at.step - 1, at.step + 1, Number.MAX_SAFE_INTEGER][j])
  buttons.forEach((b, j) => b.addEventListener('click', () => move(j)))
  slider.oninput = () => open(at.id, slider.valueAsNumber)
  function key(e: KeyboardEvent) {
    if (
      !model ||
      e.defaultPrevented ||
      e.altKey ||
      e.ctrlKey ||
      e.metaKey ||
      e.shiftKey
    )
      return
    const j = ['Home', 'ArrowLeft', 'ArrowRight', 'End'].indexOf(e.key)
    const el = document.activeElement
    if (
      j < 0 ||
      el?.closest('input,textarea,select,[contenteditable],[role=textbox]')
    )
      return
    const b = win.getBoundingClientRect()
    if (!b.height) return
    const visible = Math.min(innerHeight, b.bottom) - Math.max(0, b.top)
    if (
      !acceptsKeys(
        el === document.body ? 'page' : win.contains(el) ? 'inside' : 'outside',
        visible / Math.min(innerHeight, b.height),
      )
    )
      return
    e.preventDefault()
    move(j)
  }
  const observer = new ResizeObserver(layout)
  observer.observe(win)
  observer.observe(paper)
  document.addEventListener('keydown', key)
  void load().then(
    (data) => {
      if (disposed) return
      runs = data
      programTabs = tabs(
        'program',
        runs.map((r) => r.title),
        (i) => open(runs[i].id),
      )
      open(at.id, at.step)
    },
    () => {
      if (!disposed) win.textContent = 'Could not load the recordings.'
    },
  )
  return {
    open,
    get current() {
      return { ...at }
    },
    destroy() {
      disposed = true
      document.removeEventListener('keydown', key)
      observer.disconnect()
      win.remove()
    },
  }
}
