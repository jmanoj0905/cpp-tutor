import { chains, describeCell, type Scene } from './model'
import type { Cell, Mark } from './trace'

export const escapeText = (text: string) =>
  text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
export function source(text: string) {
  return text
    .split('\n')
    .map((line, i) => {
      const code = line
        .split(/(\/\/.*|".*?"|#include|\w+)/g)
        .map((token) => {
          const cls =
            token.startsWith('//') || token === '#include'
              ? 'comment'
              : token.startsWith('"') ||
                  (/^(iostream|vector|string|algorithm)$/.test(token) &&
                    line.startsWith('#'))
                ? 'string'
                : /^(if|else|return|for|while|using|namespace|new|delete|struct|const|nullptr)$/.test(
                      token,
                    )
                  ? 'keyword'
                  : /^(int|void|ListNode|vector|string|std)$/.test(token)
                    ? 'type'
                    : /^\d+$/.test(token)
                      ? 'number'
                      : ''
          return cls
            ? `<span class="${cls}">${escapeText(token)}</span>`
            : escapeText(token)
        })
        .join('')
      return `<div class="line"><span class="ln">${i + 1}</span><span>${code}</span><b></b></div>`
    })
    .join('')
}

const labels = (marks: Mark['first'] = [], i: number) =>
  marks
    .filter(([, v]) => v === i)
    .map(([name]) => name)
    .join(' ')
function grid(c: Cell, m: Scene) {
  const mark = m.s.marks.find((x) => x.array === c.id)
  const table = c.id === m.r.table?.id
  const rows = table ? c.children! : [c]
  const cols = rows[0].children!
  const head = cols
    .map(
      (_, j) =>
        `<th scope="col"><strong>${labels(table ? mark?.second : mark?.first, j)}</strong>${j}</th>`,
    )
    .join('')
  return `<table aria-label="${c.name}"><thead><tr>${table ? '<th></th>' : ''}${head}</tr></thead><tbody>${rows
    .map(
      (row, i) =>
        `<tr>${table ? `<th scope="row">[${i}] <strong>${labels(mark?.first, i)}</strong></th>` : ''}${row
          .children!.map((item, j) => {
            const key = String([i, j])
            const cls = [
              m.changed.has(item.id) ? 'changed' : '',
              table && m.from.has(key) ? 'from' : '',
              String(mark?.cell) === key ? 'active' : '',
              item.state ? 'unset' : '',
            ].join(' ')
            return `<td data-id="${item.id}" class="${cls}">${describeCell(item, m.cells)}</td>`
          })
          .join('')}</tr>`,
    )
    .join('')}</tbody></table>`
}

function variable(c: Cell, m: Scene) {
  const value = describeCell(c, m.cells)
  const color = c.state
    ? 'unset'
    : c.points === 'freed'
      ? 'bad'
      : c.points && c.points !== 'null'
        ? 'resolved'
        : ''
  const dot =
    c.target != null || c.points === 'freed'
      ? `<i data-pointer="${c.id}" aria-hidden="true"></i>`
      : ''
  const target = m.cells.get(c.target!)
  return `<div class="variable ${c.points !== 'freed' && m.changed.has(c.id) ? 'changed' : ''}" data-id="${c.id}"><b>${c.name}</b><span class="${color}">${escapeText(value)}</span><small>${escapeText(c.type)}</small>${dot}${target && !c.reference ? `<span class="sr">points to ${target.kind === 'struct' ? 'node ' + target.children![0].value : target.name}</span>` : ''}</div>${c.children ? grid(c, m) : ''}`
}

function heap(m: Scene) {
  if (m.r.id === 'reverse-list') {
    return `<div class="nodes"><div>ListNode ×${m.s.heap.length}</div>${chains(
      m.s.heap,
    )
      .map(
        (row) =>
          `<ol>${row
            .map((n) => {
              const [v, next] = n.children!
              return `<li data-id="${n.id}" class="${m.changed.has(v.id) || m.changed.has(next.id) ? 'changed' : ''}">${v.value}<small>${n.address}</small><span class="sr">next ${describeCell(next, m.cells)}</span></li>`
            })
            .join('')}</ol>`,
      )
      .join('')}</div>`
  }
  return m.s.heap
    .map(
      (c) =>
        `<div class="block"><b>${c.address}</b> &nbsp; ${describeCell(c, m.cells)}${grid(c, m)}<small>${c.children!.map((x, i) => `[${i}] ${x.address}`).join(' ')}</small></div>`,
    )
    .join('')
}

export function memory(m: Scene) {
  return `<div class="diagram ${m.r.table ? 'matrix' : ''} ${m.s.heap.length ? 'split' : ''}"><section class="stack"><div class="heading">STACK <small>${m.heapNote}</small></div>${m.s.frames
    .slice()
    .reverse()
    .map(
      (f, i) =>
        `<section class="frame ${i ? '' : 'running'}"><div class="heading">${escapeText(f.label)}<small>${i ? '' : 'running now'}</small></div>${f.cells.map((c) => variable(c, m)).join('')}</section>`,
    )
    .join(
      '',
    )}</section>${m.s.heap.length ? `<section class="heap"><div class="heading">HEAP</div>${heap(m)}</section>` : ''}</div>`
}

export function tree(m: Scene) {
  const calls = m.r.calls
  const running = calls.findLastIndex((c) => c.enter <= m.i && c.exit >= m.i)
  function branch(parent: number): string {
    const children = calls
      .map((c, j) => {
        if (c.parent !== parent) return ''
        const state =
          c.enter > m.i
            ? 'future'
            : c.exit < m.i
              ? 'finished'
              : j === running
                ? 'running'
                : 'waiting'
        return `<li><span class="${state}"><span class="sr">${state} </span>${escapeText(state === 'finished' ? c.done : c.label).replace(' → ', '<span class="answer"> → </span>')}</span>${branch(j)}</li>`
      })
      .join('')
    return children ? `<ul>${children}</ul>` : ''
  }
  return `<div class="tree">${branch(-1)}</div>`
}

export function output(m: Scene) {
  const e = m.s.event === 'error' && m.r.error
  return `<div class="output">${m.s.out ? `OUTPUT<pre>${escapeText(m.s.out)}</pre>` : 'Output: nothing printed yet'}</div>${e ? `<section class="failure"><b>${e.title}</b> on line ${m.s.line}<p>${e.meaning}</p><p>${e.why}</p><div>${e.detail}</div>${e.stopped}</section>` : ''}`
}
