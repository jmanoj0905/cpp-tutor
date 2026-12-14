// Selector -> logical id rules for the web reference capture
// (scripts/ui-parity/capture.cjs). A plain script evaluated inside the page; it
// defines uiParityWalk(opts), which returns { nodes, errors }: the scene's
// nodes in DOM order, and every element it could not name. capture.cjs fails
// the case on any error. opts.code is the editor's source text (used to number
// CodeMirror lines); opts.allowDuplicateIds suffixes repeated ids with ~2, ~3
// instead of reporting them (an explicit opt-out, never the default).
//
// The ids follow the UI parity id conventions. Ids this file adds in the same
// style (the desktop dump must spell them the same way):
//   topbar.hint is the "Tracing can take..." span; divider.stdout and
//   divider.memory are the stdout/memory and stack/heap splitters;
//   stdout.title; code.gutters (the gutter strip); code.fold[N];
//   code.marker.error (the compile-error cross); vcr.mark[S] (step marks, S =
//   0-based step); vcr.tick[S] (breakpoint hits); vcr.clear; vcr.notice;
//   tabs.calltree.dot; ub.title, ub.address, ub.step, ub.meaning, ub.why,
//   ub.detail, ub.stopped; stack.restore and heap.restore (the "view off ...
//   restore" rows); frame[I:fn]/internals (the "N internals" row).
//   Cell parts besides label/type/value: <cell>/port (pointer dot),
//   <cell>/badge (priority_queue min/max badge), <cell>/chip (the cell-head
//   toggle chip), <cell>/children (the children box), <cell>/more ("... N
//   more"). A child whose label is one of those part names (a map entry's
//   key/value pair has a child labelled "value") is @name. A child with no
//   visible label (a string's character boxes) is [i] by position.
// Ids only the desktop dump emits (crates/app/src/scene.rs and the views;
// the site has no counterpart, so they show as Extra): topbar.open,
// topbar.save, topbar.lang (C/C++ toggle or label), topbar.file,
// topbar.commands, topbar.help; env, env.text, env.retry (the Docker status
// banner); error.title and error.text (the compile/run error in the right
// pane; error is that pane); status, status.title, status.hint (recording in
// progress); empty.title, empty.hint, empty.detail; code.stdin (the "stdin is
// empty" hint); vcr.thumb (the slider's square); limit (the step-limit
// label); tabs.calllog, tabs.heap, tabs.shapes, tabs.dp; ub.recorder (the
// "Recorder message" header) and ub.message (its body); <cell>/header (a
// container's tinted header when only its summary changed).
// Matrix cells get their row index as an extra segment (edges/[1]/[2]). A DP
// table panel is its variable's box: <var>/label, /mode, /chip.heat,
// /chip.show, /chip.raw, /[i] or /[r][c] (grid cells by coordinate),
// /col[c], /row[r], /index[i], /arrow[i] (read arrows), /detail.
// Text is the rendered text (innerText, so CSS uppercase applies); ids use the
// untransformed label text.
//
// Visibility (the desktop dump mirrors this): an element is recorded only if
//   - its box has some extent (width or height > 0),
//   - its computed visibility is not hidden and display is not none, and
//   - some part of its rect survives clipping by the viewport and by every
//     ancestor whose overflow is not visible (scroll panes, overflow:hidden);
//     an element clipped away entirely, e.g. scrolled out of its pane, is left
//     out.
// A partly visible element keeps its full, unclipped rect. Opacity does not
// decide visibility (ghosts are recorded with their opacity).
//
// Paint: font.weight is the face actually drawn. The site loads JetBrains Mono
// 400/500/700 only, so the CSS weight is snapped to those by CSS font
// matching (600 -> 700). A connector's border is dashed when its computed
// stroke-dasharray is set, else solid, in its computed stroke colour.

function uiParityWalk(opts) {
  opts = opts || {};
  const collapse = (s) => (s || '').replace(/\s+/g, ' ').trim();
  const label = (el) => collapse(el && el.textContent);

  // ── memory: ids from data-cell-id nesting and visible labels ──────────────
  const cellIds = new Map();
  const memory = document.querySelector('.memory');
  const isCell = (el) => el.hasAttribute && el.hasAttribute('data-cell-id');
  const parentCell = (el) => el.parentElement && el.parentElement.closest('[data-cell-id]');

  function frameId(frame) {
    // MemoryView renders the globals box first, titled "Globals", only when
    // there are globals; the call frames follow, main first.
    const frames = [...frame.parentElement.querySelectorAll(':scope > .frame')];
    const name = (f) => label(f.querySelector(':scope > .frame-name'));
    const isGlobals = (f) => f === frames[0] && name(f) === 'Globals';
    if (isGlobals(frame)) return 'globals';
    return `frame[${frames.filter((f) => !isGlobals(f)).indexOf(frame)}:${name(frame)}]`;
  }

  const PARTS = new Set(['label', 'type', 'value', 'port', 'badge', 'chip', 'children', 'more', 'header', 'internals']);
  function segment(cell) {
    const name = cell.classList.contains('cell')
      ? label(cell.querySelector(':scope > .cell-head > .cell-name'))
      : cell.classList.contains('dp-panel')
        ? label(cell.querySelector(':scope > .dp-header > .dp-name'))
        : '';
    // A child labelled like a part ("value" in a map entry) would collide
    // with that part's id, so its segment gets an @.
    if (name) return PARTS.has(name) ? `@${name}` : name;
    const siblings = [...cell.parentElement.children].filter(isCell);
    return `[${siblings.indexOf(cell)}]`;
  }

  function cellId(cell) {
    if (cellIds.has(cell)) return cellIds.get(cell);
    let id = null;
    const up = parentCell(cell);
    if (up) {
      // A matrix row is a display:contents wrapper, not a cell: its index is
      // the row segment (edges/[1]/[2]).
      const row = cell.parentElement.matches('.matrix-row')
        ? `/[${[...cell.parentElement.parentElement.children].indexOf(cell.parentElement)}]`
        : '';
      const base = cellId(up);
      id = base && `${base}${row}/${segment(cell)}`;
    } else if (cell.parentElement && cell.parentElement.matches('.frame-cells')) {
      const holder = cell.parentElement.parentElement;
      if (holder.matches('.stack-pane > .frame')) {
        id = `${frameId(holder)}/${segment(cell)}`;
      } else if (holder.matches('.heap-pane')) {
        const tops = [...cell.parentElement.children].filter(isCell);
        id = `heap[${tops.indexOf(cell)}]`;
      }
    }
    cellIds.set(cell, id);
    return id;
  }
  const ownerCell = (el) => {
    const cell = el.closest('[data-cell-id]');
    return cell && cellId(cell);
  };
  const part = (name) => (el) => {
    const id = ownerCell(el);
    return id && `${id}/${name}`;
  };

  // ── code: CodeMirror line numbers ─────────────────────────────────────────
  const lineEls = [...document.querySelectorAll('.codepanel .cm-content > .cm-line')];
  const code = typeof opts.code === 'string' ? opts.code : null;
  function lineNumber(el) {
    // CodeMirror keeps its view tile on the DOM node; posAtStart is the line's
    // document offset. Only rendered lines are in the DOM, so plain counting
    // is the fallback for a fully rendered document.
    const tile = el.cmTile || el.cmView;
    if (code !== null && tile && typeof tile.posAtStart === 'number') {
      return code.slice(0, tile.posAtStart).split('\n').length;
    }
    return lineEls.indexOf(el) + 1;
  }
  const lineAtY = (el) => {
    const r = el.getBoundingClientRect();
    const mid = r.top + r.height / 2;
    const line = lineEls.find((l) => {
      const lr = l.getBoundingClientRect();
      return mid >= lr.top && mid < lr.bottom;
    });
    return line ? lineNumber(line) : null;
  };

  const errors = [];
  const describe = (el) => {
    const cls = typeof el.className === 'string' ? el.className : (el.getAttribute('class') || '');
    return `<${el.tagName.toLowerCase()}${cls ? ` class="${cls}"` : ''}> "${label(el).slice(0, 60)}"`;
  };
  const byText = (map) => (el) => map[label(el)] || errors.push(`no id for text "${label(el)}" in ${describe(el)}`) && null;

  // ── connectors: endpoints from the path's own geometry ────────────────────
  function connector(el) {
    const svg = el.ownerSVGElement;
    const container = svg && svg.parentElement;
    if (!container) {
      errors.push(`connector ${describe(el)}: not inside an svg with a container`);
      return null;
    }
    const origin = container.getBoundingClientRect();
    const nums = (el.getAttribute('d') || '').match(/-?\d+(\.\d+)?(e-?\d+)?/g);
    if (!nums || nums.length < 4) {
      errors.push(`connector ${describe(el)}: path d="${el.getAttribute('d') || ''}" has no start and end point`);
      return null;
    }
    const [sx, sy] = [Number(nums[0]), Number(nums[1])];
    const [tx, ty] = [Number(nums[nums.length - 2]), Number(nums[nums.length - 1])];
    const rel = (n) => {
      const r = n.getBoundingClientRect();
      return { left: r.left - origin.left, right: r.right - origin.left, mid: (r.top + r.bottom) / 2 - origin.top };
    };
    const near = (a, b) => Math.abs(a - b) < 0.5;
    // connectorGeometry.ts: source = (port.right, port.midY), target = (cell.left, cell.midY)
    const port = [...container.querySelectorAll('[data-port-id]')].find((p) => {
      const r = rel(p);
      return near(r.right, sx) && near(r.mid, sy);
    });
    const target = [...container.querySelectorAll('[data-cell-id]')].find((c) => {
      const r = rel(c);
      return near(r.left, tx) && near(r.mid, ty);
    });
    const from = port && ownerCell(port);
    const to = target && cellId(target);
    if (!from) errors.push(`connector ${el.getAttribute('d')}: no port at its start (${sx}, ${sy})`);
    if (!to) errors.push(`connector ${el.getAttribute('d')}: no cell at its end (${tx}, ${ty})`);
    return from && to ? { id: `conn[${from}]`, text: to } : null;
  }

  // ── the rules, in no particular order; nodes come out in DOM order ───────
  // id: a string, or a function of the element returning the id. A visible
  // element whose id comes back null is an error, unless the rule is optional.
  // text: record the element's visible text, font and text colour.
  const RULES = [
    // shell
    { sel: 'header.topbar', id: 'topbar' },
    { sel: 'header.topbar h1', id: 'topbar.title', text: true },
    { sel: 'header.topbar .trace-hint', id: 'topbar.hint', text: true },
    { sel: 'header.topbar button.run', id: 'topbar.run', text: true },
    { sel: 'pre.error', id: 'error', text: true },
    { sel: 'main.workspace', id: 'split' },
    { sel: 'main.workspace > .divider', id: 'divider' },
    { sel: '.empty-state', id: 'empty', text: true },
    { sel: '.help-panel', id: 'help' },

    // code pane
    { sel: '.left-col > .codepanel', id: 'code' },
    { sel: '.codepanel .cm-gutters', id: 'code.gutters' },
    { sel: '.codepanel .cm-content > .cm-line', id: (el) => `code.line[${lineNumber(el)}]`, text: true },
    { sel: '.codepanel .cm-lineNumbers .cm-gutterElement', id: (el) => { const n = lineAtY(el); return n && `code.gutter[${n}]`; }, text: true },
    // A fold gutter row without a marker draws nothing and is skipped.
    { sel: '.codepanel .cm-foldGutter .cm-gutterElement', id: (el) => { const n = label(el) && lineAtY(el); return n && `code.fold[${n}]`; }, text: true, optional: (el) => !label(el) },
    { sel: '.codepanel .exec-arrow.red', id: 'code.marker.next', text: true },
    { sel: '.codepanel .exec-arrow.green', id: 'code.marker.prev', text: true },
    { sel: '.codepanel .error-marker', id: 'code.marker.error', text: true },

    // VCR
    { sel: '.left-col > .vcr', id: 'vcr' },
    { sel: '.vcr .vcr-buttons > button', id: byText({ '<< First': 'vcr.first', '< Prev': 'vcr.prev', 'Next >': 'vcr.next', 'Last >>': 'vcr.last', 'Clear breakpoints': 'vcr.clear' }), text: true },
    { sel: '.vcr input[type="range"]', id: 'vcr.slider' },
    { sel: '.vcr .step-mark', id: (el) => `vcr.mark[${[...el.parentElement.children].indexOf(el)}]` },
    { sel: '.vcr .tick', id: (el) => `vcr.tick[${el.getAttribute('data-step')}]` },
    { sel: '.vcr .counter', id: 'vcr.counter', text: true },
    { sel: '.vcr .bp-dead-notice', id: 'vcr.notice', text: true },

    // stdout, UB report, tabs
    { sel: '.right-col > .stdout-region', id: 'stdout' },
    { sel: '.stdout-region > .stdout-title', id: 'stdout.title', text: true },
    { sel: '.stdout-region > pre.stdout-bar', id: 'stdout.text', text: true },
    { sel: '.right-col > .divider-h', id: 'divider.stdout' },
    { sel: '.ub-panel', id: 'ub' },
    { sel: '.ub-panel .ub-title', id: 'ub.title', text: true },
    { sel: '.ub-panel .ub-address', id: 'ub.address', text: true },
    { sel: '.ub-panel .ub-step', id: 'ub.step', text: true },
    { sel: '.ub-panel .ub-meaning', id: 'ub.meaning', text: true },
    { sel: '.ub-panel .ub-why', id: 'ub.why', text: true },
    { sel: '.ub-panel .ub-detail', id: 'ub.detail', text: true },
    { sel: '.ub-panel .ub-stopped', id: 'ub.stopped', text: true },
    { sel: '.mem-region > .panel-tabs', id: 'tabs' },
    { sel: '.mem-region > .panel-tabs > [role="tab"]', id: byText({ Memory: 'tabs.memory', 'Call Tree': 'tabs.calltree', Graph: 'tabs.graph' }), text: true },
    { sel: '.panel-tabs .tab-dot', id: 'tabs.calltree.dot' },

    // memory panes and frames
    { sel: '.memory .stack-pane', id: 'stack' },
    { sel: '.memory .stack-pane > h3', id: 'stack.title', text: true },
    { sel: '.memory .stack-pane > .internals-toggle', id: 'stack.restore', text: true },
    { sel: '.memory .panes > .divider', id: 'divider.memory' },
    { sel: '.memory .heap-pane', id: 'heap' },
    { sel: '.memory .heap-pane > h3', id: 'heap.title', text: true },
    { sel: '.memory .heap-pane > .internals-toggle', id: 'heap.restore', text: true },
    { sel: '.memory .stack-pane > .frame', id: frameId },
    { sel: '.memory .stack-pane > .frame > .frame-name', id: (el) => { const f = frameId(el.parentElement); return f === 'globals' ? 'globals.title' : `${f}/header`; }, text: true },
    { sel: '.memory .stack-pane > .frame > .frame-cells > .internals-toggle', id: (el) => `${frameId(el.closest('.frame'))}/internals`, text: true },

    // cells and their parts
    { sel: '.memory [data-cell-id]', id: (el) => cellId(el), text: (el) => el.classList.contains('char-box') },
    { sel: '.memory .cell > .cell-head > .cell-name', id: part('label'), text: true },
    { sel: '.memory .cell > .cell-head > .cell-type', id: part('type'), text: true },
    { sel: '.memory .cell > .cell-head > .cell-value', id: part('value'), text: true },
    { sel: '.memory .cell > .cell-head .port', id: part('port') },
    { sel: '.memory .cell > .cell-head > .heap-badge', id: part('badge'), text: true },
    { sel: '.memory .cell > .cell-head > .cell-chip', id: part('chip'), text: true },
    { sel: '.memory .cell > .cell-children, .memory .cell > .matrix, .memory .cell > .matrix-slices', id: part('children') },
    { sel: '.memory .cell .more-toggle', id: part('more'), text: true },

    // DP tables (dp/DpTablePanel.tsx): the panel is the variable's box
    { sel: '.memory .dp-panel > .dp-header > .dp-name', id: part('label'), text: true },
    { sel: '.memory .dp-panel > .dp-header > .dp-mode', id: part('mode'), text: true },
    { sel: '.memory .dp-panel > .dp-header > .dp-heat-toggle', id: part('chip.heat'), text: true },
    { sel: '.memory .dp-panel > .dp-header > .dp-show-toggle', id: part('chip.show'), text: true },
    { sel: '.memory .dp-panel > .dp-header > .dp-generic-toggle', id: part('chip.raw'), text: true },
    { sel: '.memory .dp-panel .dp-cell', id: (el) => { const o = ownerCell(el); return o && `${o}/[${el.getAttribute('data-coord').split(',').join('][')}]`; }, text: true },
    { sel: '.memory .dp-panel .dp-col-head > span', id: (el) => { const o = ownerCell(el); return o && `${o}/col[${[...el.parentElement.children].indexOf(el)}]`; }, text: true },
    { sel: '.memory .dp-panel .dp-row-head > span', id: (el) => { const o = ownerCell(el); return o && `${o}/row[${[...el.parentElement.children].indexOf(el)}]`; }, text: true },
    { sel: '.memory .dp-panel > .dp-indices > span', id: (el) => { const o = ownerCell(el); return o && `${o}/index[${[...el.parentElement.children].indexOf(el)}]`; }, text: true },
    { sel: '.memory .dp-panel .dp-arrows path', id: (el) => { const o = ownerCell(el); return o && `${o}/arrow[${[...el.parentElement.children].indexOf(el)}]`; }, stroke: true },
    { sel: '.memory .dp-panel > .dp-detail', id: part('detail'), text: true },

    // pointer arrows
    { sel: '.memory svg.connectors path.connector', id: (el) => { const c = connector(el); return c && c.id; }, connector: true },
  ];

  // ── geometry and paint ────────────────────────────────────────────────────
  const round = (v) => Math.round(v * 100) / 100;
  function hex(css) {
    const m = /^rgba?\(([^)]+)\)$/.exec((css || '').trim());
    if (!m) return css;
    const p = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
    const h = (v) => Math.round(v).toString(16).padStart(2, '0');
    const a = p.length > 3 ? p[3] : 1;
    return `#${h(p[0])}${h(p[1])}${h(p[2])}${a < 1 ? h(a * 255) : ''}`;
  }
  const transparent = (css) => {
    const m = /^rgba\(([^)]+)\)$/.exec((css || '').trim());
    return css === 'transparent' || (m && Number(m[1].split(/[\s,/]+/).filter(Boolean)[3]) === 0);
  };
  const STYLES = { dotted: 'dotted', solid: 'solid', dashed: 'dashed', double: 'solid', groove: 'solid', ridge: 'solid', inset: 'solid', outset: 'solid' };
  function border(cs) {
    const edges = ['Top', 'Right', 'Bottom', 'Left'].map((s) => {
      const style = STYLES[cs[`border${s}Style`]] || 'none';
      const width = style === 'none' ? 0 : round(parseFloat(cs[`border${s}Width`]) || 0);
      return width > 0 ? { style, width, color: hex(cs[`border${s}Color`]) } : { style: 'none', width: 0, color: hex(cs[`border${s}Color`]) };
    });
    if (edges.every((e) => e.style === 'none')) return null;
    const same = edges.every((e) => e.style === edges[0].style && e.width === edges[0].width && e.color === edges[0].color);
    return same ? edges[0] : { ...edges[0], sides: edges };
  }
  function opacity(el) {
    let o = 1;
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) o *= parseFloat(getComputedStyle(n).opacity);
    return round(o);
  }
  function zIndex(el) {
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      const cs = getComputedStyle(n);
      if (cs.position !== 'static' && cs.zIndex !== 'auto') return parseInt(cs.zIndex, 10) || 0;
    }
    return 0;
  }
  // Skip what the learner cannot see: no box, hidden, or clipped away
  // entirely by the viewport or a scrolling ancestor.
  function visible(el, r) {
    if (r.width === 0 && r.height === 0) return false;
    const cs = getComputedStyle(el);
    if (cs.visibility === 'hidden' || cs.display === 'none') return false;
    let [l, t, ri, b] = [Math.max(r.left, 0), Math.max(r.top, 0), Math.min(r.right, innerWidth), Math.min(r.bottom, innerHeight)];
    for (let n = el.parentElement; n && n !== document.documentElement; n = n.parentElement) {
      const ncs = getComputedStyle(n);
      if (ncs.overflowX === 'visible' && ncs.overflowY === 'visible') continue;
      const nr = n.getBoundingClientRect();
      [l, t, ri, b] = [Math.max(l, nr.left), Math.max(t, nr.top), Math.min(ri, nr.right), Math.min(b, nr.bottom)];
    }
    return ri > l && b > t;
  }

  const matched = new Map();
  for (const rule of RULES) {
    for (const el of document.querySelectorAll(rule.sel)) {
      if (!matched.has(el)) matched.set(el, rule);
    }
  }
  const ordered = [...matched.keys()].sort((a, b) =>
    a === b ? 0 : a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1);

  // CSS font matching (CSS Fonts 4, 5.2) against the loaded weights.
  const FACES = [400, 500, 700];
  function drawnWeight(w) {
    if (FACES.includes(w)) return w;
    const up = FACES.filter((f) => f > w);
    const down = FACES.filter((f) => f < w).reverse();
    if (w >= 400 && w <= 500) {
      const mid = FACES.filter((f) => f > w && f <= 500);
      return mid[0] || down[0] || up[0];
    }
    return w < 400 ? (down[0] || up[0]) : (up[0] || down[0]);
  }

  const nodes = [];
  const seen = new Map();
  for (const el of ordered) {
    const rule = matched.get(el);
    const r = el.getBoundingClientRect();
    if (!visible(el, r)) continue;
    let id = typeof rule.id === 'function' ? rule.id(el) : rule.id;
    if (!id) {
      const optional = typeof rule.optional === 'function' ? rule.optional(el) : rule.optional;
      if (!optional) errors.push(`no id for ${describe(el)} (rule ${rule.sel})`);
      continue;
    }
    const count = (seen.get(id) || 0) + 1;
    seen.set(id, count);
    if (count > 1) {
      if (!opts.allowDuplicateIds) {
        errors.push(`duplicate id ${id} for ${describe(el)}`);
        continue;
      }
      id = `${id}~${count}`;
    }
    const cs = getComputedStyle(el);
    const node = { id, rect: [round(r.left), round(r.top), round(r.width), round(r.height)] };
    // Computed once: the id function above already pushed any connector error.
    const conn = rule.connector ? connector(el) : null;
    if (rule.connector && !conn) continue;
    if (rule.connector || rule.stroke) {
      const dashed = cs.strokeDasharray && cs.strokeDasharray !== 'none';
      node.border = { style: dashed ? 'dashed' : 'solid', width: round(parseFloat(cs.strokeWidth) || 0), color: hex(cs.stroke) };
      if (conn) node.text = conn.text;
    } else {
      if (!transparent(cs.backgroundColor)) node.fill = hex(cs.backgroundColor);
      const b = border(cs);
      if (b) node.border = b;
      const wantText = typeof rule.text === 'function' ? rule.text(el) : rule.text;
      const text = wantText ? collapse(el.innerText) : '';
      if (text) {
        node.text = text;
        node.font = { size: round(parseFloat(cs.fontSize)), weight: drawnWeight(parseInt(cs.fontWeight, 10) || 400) };
        node.color = hex(cs.color);
      }
    }
    const o = opacity(el);
    if (o !== 1) node.opacity = o;
    const z = zIndex(el);
    if (z !== 0) node.z = z;
    nodes.push(node);
  }
  // A memory cell no rule could name (a layout this file does not know yet)
  // fails the capture, visible or not: its whole subtree would go unnamed.
  for (const el of document.querySelectorAll('.memory [data-cell-id]')) {
    if (!cellId(el)) errors.push(`no id for memory cell ${describe(el)}`);
  }
  return { nodes, errors: [...new Set(errors)] };
}
