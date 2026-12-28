import { route, type Scene } from './model'

let serial = 0
export function arrows(svg: SVGSVGElement) {
  const id = 'tip' + serial++
  svg.innerHTML = `<defs>${['blue', 'ink'].map((color) => `<marker id="${id}${color}" viewBox="0 0 6 6" refX="6" refY="3" markerWidth="6" markerHeight="6" orient="auto"><path fill="var(--${color})" d="M0 0L6 3L0 6Z"/></marker>`).join('')}</defs>`
  const paths = new Map<number, SVGPathElement>()
  return (paper: HTMLElement, m: Scene) => {
    const old = new Set(paths.keys())
    const box = paper.getBoundingClientRect()
    const scale = box.width / paper.offsetWidth
    function rect(el: Element) {
      const r = el.getBoundingClientRect()
      const left = (r.left - box.left) / scale,
        top = (r.top - box.top) / scale,
        right = (r.right - box.left) / scale,
        bottom = (r.bottom - box.top) / scale
      return {
        left,
        right,
        top,
        bottom,
        x: (left + right) / 2,
        y: (top + bottom) / 2,
      }
    }
    function draw(key: number, points: number[][], color = 'blue') {
      old.delete(key)
      let path = paths.get(key)
      if (!path) {
        path = document.createElementNS('http://www.w3.org/2000/svg', 'path')
        paths.set(key, path)
        svg.append(path)
      }
      path.setAttribute('stroke', 'var(--' + color + ')')
      path.setAttribute(
        'marker-end',
        color === 'red' ? 'none' : `url(#${id}${color})`,
      )
      path.setAttribute('stroke-dasharray', color === 'red' ? '3 3' : 'none')
      path.setAttribute('d', 'M' + points.map((p) => p.join(' ')).join(' L'))
    }
    if (scale) {
      const stack = rect(paper.querySelector('.stack')!)
      paper
        .querySelectorAll<HTMLElement>('[data-pointer]')
        .forEach((dot, lane) => {
          const c = m.cells.get(Number(dot.dataset.pointer))!
          const { x, y } = rect(dot)
          if (c.points === 'freed')
            return draw(
              c.id,
              [
                [x, y],
                [x + 24, y],
              ],
              'red',
            )
          const t = rect(paper.querySelector(`[data-id="${c.target}"]`)!)
          const bend = stack.right + 6
          if (c.reference)
            draw(c.id, [
              [x, y],
              [bend, y],
              [bend, t.y],
              [t.right, t.y],
            ])
          else if (m.r.id === 'story') {
            const points = route(x, -y, t.x - 3, -t.bottom, bend, lane)
            draw(
              c.id,
              points.map(([a, b]) => [a, -b]),
            )
          } else draw(c.id, route(x, y, t.x - 8, t.top, bend, lane))
        })
      for (const el of paper.querySelectorAll<HTMLElement>('li[data-id]')) {
        const next = m.cells.get(Number(el.dataset.id))!.children![1]
        if (next.target == null) continue
        const a = rect(el),
          b = rect(paper.querySelector(`[data-id="${next.target}"]`)!)
        const points =
          Math.abs(a.y - b.y) < 1
            ? [
                [a.right, a.y],
                [b.left, b.y],
              ]
            : [
                [a.x, a.bottom],
                [a.x, a.bottom + 6],
                [b.left - 9, a.bottom + 6],
                [b.left - 9, b.y],
                [b.left, b.y],
              ]
        draw(next.id, points, 'ink')
      }
    }
    for (const key of old) {
      paths.get(key)!.remove()
      paths.delete(key)
    }
  }
}
