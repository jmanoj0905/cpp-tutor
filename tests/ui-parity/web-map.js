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
// Ids added for the full case corpus (Task 5):
//   help.backdrop, help.title, help.close, help.row[i] (0-based table row),
//     help.row[i].keys, help.row[i].desc.
//   code.cursor (the editor's caret); code.breakpoint[N] and code.dead[N]
//     are a breakpoint line's 3px left bar (live, or never reached).
//   tabs.mode (the tree | log strip), tabs.tree, tabs.log.
//   Call tree: tree (the panel), tree.canvas, tree.node[K] (K = the call's
//     index in time order, main = 0), tree.node[K].label, tree.edge[K] (the
//     edge into call K), tree.zoom, tree.zoom.in, tree.zoom.out.
//   Call log: log, log.list, log.node[K], log.node[K].fold, .label, .count.
//   Node detail (tree and log): detail, detail.title, detail.close,
//     detail.row[<name>] (an argument, "returns" or "frame"), .key, .value,
//     detail.steps.
//   Graph tab: graph, graph.view, graph.view.auto|graph|grid, graph.canvas,
//     graph.empty, graph.node[i] (drawing order), graph.node[i].label, .ring,
//     .finger, .order, .dist, graph.edge[i], graph.edge[i].weight, .label,
//     graph.detail, graph.detail.text, graph.detail.close.
//   Shapes in the heap pane: shapes[T] (T = the type name), shapes[T].head,
//     .title, .raw, shapes[T].node[i] (box order), shapes[T].edge[i],
//     shapes[T].edge[i].label, shapes[T].detail, .detail.title,
//     .detail.close, .detail.steps; the detail's cell is
//     shapes[T].detail/<label>/... like a memory cell.
//   Heap-tree popup: heaptree, heaptree.head, .title, .badge, .step, .close,
//     heaptree.edge[i]; its nodes are cells, heaptree/[i]/...
//   DP: <var>/detail.close.
//   Decorations: an outline is its own node <id>.outline (rect grown by
//   offset + width, border in the outline's style); a box-shadow ring is
//   <id>.inset (inside the box) or <id>.ring (outside it); an inset bar on
//   the left edge is <id>.inset with a fill. Any other box-shadow fails.
//   SVG shapes record fill and stroke (a dash of at most 1 is dotted); SVG
//   text records its fill as the text colour.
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
    } else if (cell.matches('.shape-node')) {
      // A shape node is a heap object drawn as a box in its type's panel.
      const nodes = [...cell.parentElement.querySelectorAll(':scope > .shape-node')];
      id = `${shapeId(cell)}.node[${nodes.indexOf(cell)}]`;
    } else if (cell.parentElement && cell.parentElement.matches('.heap-node')) {
      id = `heaptree/${segment(cell)}`;
    } else if (cell.parentElement && cell.parentElement.matches('.shape-detail')) {
      id = `${shapeId(cell)}.detail/${segment(cell)}`;
    }
    cellIds.set(cell, id);
    return id;
  }
  // A heap-pane shape panel is named by its type: shapes[TreeNode].
  function shapeId(el) {
    const panel = el.closest('.shape-panel');
    const t = panel && (panel.getAttribute('data-testid') || '').replace(/^shape-/, '');
    return t ? `shapes[${t}]` : null;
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
  // The call tree's and call log's node K is the K-th call of the run in time
  // order (main = 0), the order buildCallTree numbers them in.
  const callIndex = (el, prefix) => {
    const m = /-(\d+)$/.exec(el.getAttribute('data-testid') || '');
    return m ? `${prefix}[${m[1]}]` : null;
  };
  const treeNode = (el) => callIndex(el.closest('.ct-node'), 'tree.node');
  const logNode = (el) => callIndex(el.closest('.cl-node'), 'log.node');
  // Graph nodes and edges by their drawing order in the scene.
  const graphNode = (el) => {
    const g = el.closest('g.graph-node');
    return `graph.node[${[...g.parentElement.querySelectorAll(':scope > g.graph-node')].indexOf(g)}]`;
  };
  const graphEdge = (el) => {
    const g = el.parentElement;
    return `graph.edge[${[...g.parentElement.querySelectorAll(':scope > g:not(.graph-node)')].indexOf(g)}]`;
  };
  const shapeEdge = (line) => {
    const s = shapeId(line);
    return s && `${s}.edge[${[...line.closest('.shape-edges').querySelectorAll('.shape-edge')].indexOf(line)}]`;
  };
  const indexIn = (prefix, sel) => (el) => `${prefix}[${[...el.parentElement.querySelectorAll(`:scope > ${sel}`)].indexOf(el)}]`;
  const helpRow = (el) => {
    const tr = el.closest('tr');
    return `help.row[${[...tr.parentElement.children].indexOf(tr)}]`;
  };
  const detailRow = (el) => {
    const row = el.closest('.ct-detail-rows > div');
    return `detail.row[${label(row.querySelector(':scope > dt'))}]`;
  };
  const shapePart = (name) => (el) => { const s = shapeId(el); return s && `${s}${name}`; };

  const RULES = [
    // shell
    { sel: 'header.topbar', id: 'topbar' },
    { sel: 'header.topbar h1', id: 'topbar.title', text: true },
    { sel: 'header.topbar .trace-hint', id: 'topbar.hint', text: true },
    { sel: 'header.topbar button.run', id: 'topbar.run', text: true },
    { sel: 'pre.error', id: 'error', text: true },
    { sel: 'main.workspace', id: 'split' },
    { sel: 'main.workspace > .divider', id: 'divider' },
    { sel: '.graph-panel > .empty-state', id: 'graph.empty', text: true },
    { sel: '.empty-state', id: 'empty', text: true },
    { sel: '.help-backdrop', id: 'help.backdrop' },
    { sel: '.help-panel', id: 'help' },
    { sel: '.help-panel .help-head > h2', id: 'help.title', text: true },
    { sel: '.help-panel .help-head > .help-close', id: 'help.close', text: true },
    { sel: '.help-panel .help-table tr', id: helpRow },
    { sel: '.help-panel .help-table td.help-keys', id: (el) => `${helpRow(el)}.keys`, text: true },
    { sel: '.help-panel .help-table td', id: (el) => `${helpRow(el)}.desc`, text: true },

    // code pane
    { sel: '.left-col > .codepanel', id: 'code' },
    { sel: '.codepanel .cm-gutters', id: 'code.gutters' },
    // A breakpoint is the line's 3px left bar (an inset box-shadow): its own
    // node, code.breakpoint[N], or code.dead[N] on a line the trace never runs.
    { sel: '.codepanel .cm-content > .cm-line', id: (el) => `code.line[${lineNumber(el)}]`, text: true,
      strip: (el) => el.classList.contains('cm-bp-dead') ? `code.dead[${lineNumber(el)}]`
        : el.classList.contains('cm-bp') ? `code.breakpoint[${lineNumber(el)}]` : null },
    { sel: '.codepanel .cm-cursor-primary', id: 'code.cursor' },
    { sel: '.codepanel .cm-lineNumbers .cm-gutterElement', id: (el) => { const n = lineAtY(el); return n && `code.gutter[${n}]`; }, text: true,
      textStyle: (el) => el.querySelector('.cm-lineNumber-current') || el },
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

    // call tree | log (viz/CallTreePanel.tsx, CallLogPanel.tsx, NodeDetail.tsx)
    { sel: '.calltree-region > .calltree-mode', id: 'tabs.mode' },
    { sel: '.calltree-region > .calltree-mode > [role="tab"]', id: byText({ tree: 'tabs.tree', log: 'tabs.log' }), text: true },
    { sel: '.calltree', id: 'tree' },
    { sel: '.calltree > .calltree-svg', id: 'tree.canvas' },
    { sel: '.calltree-svg line.ct-edge', id: (el) => { const n = el.nextElementSibling; return n && callIndex(n, 'tree.edge'); }, stroke: true },
    { sel: '.calltree-svg .ct-node > rect', id: treeNode, svg: true },
    { sel: '.calltree-svg .ct-node > text', id: (el) => `${treeNode(el)}.label`, svgText: true },
    { sel: '.calltree > .calltree-zoom', id: 'tree.zoom' },
    { sel: '.calltree-zoom > button', id: (el) => ({ 'Zoom in': 'tree.zoom.in', 'Zoom out': 'tree.zoom.out' })[el.getAttribute('aria-label')], text: true },
    { sel: '.calllog', id: 'log' },
    { sel: '.calllog > .calllog-list', id: 'log.list' },
    { sel: '.calllog-list > .cl-node', id: logNode },
    { sel: '.cl-node > .cl-fold', id: (el) => `${logNode(el)}.fold`, text: true },
    { sel: '.cl-node > .cl-label', id: (el) => `${logNode(el)}.label`, text: true },
    { sel: '.cl-node > .cl-count', id: (el) => `${logNode(el)}.count`, text: true },
    { sel: '.ct-detail', id: 'detail' },
    { sel: '.ct-detail > .ct-detail-head > .ct-detail-title', id: 'detail.title', text: true },
    { sel: '.ct-detail > .ct-detail-head > .close-btn', id: 'detail.close', text: true },
    { sel: '.ct-detail-rows > div', id: detailRow },
    { sel: '.ct-detail-rows > div > dt', id: (el) => `${detailRow(el)}.key`, text: true },
    { sel: '.ct-detail-rows > div > dd', id: (el) => `${detailRow(el)}.value`, text: true },
    { sel: '.ct-detail > .ct-detail-steps', id: 'detail.steps', text: true },

    // graph tab (viz/graph/GraphPanel.tsx)
    { sel: '.graph-panel', id: 'graph' },
    { sel: '.graph-panel > .graph-view-toggle', id: 'graph.view' },
    { sel: '.graph-view-toggle > [role="tab"]', id: byText({ auto: 'graph.view.auto', graph: 'graph.view.graph', grid: 'graph.view.grid' }), text: true },
    { sel: '.graph-canvas > .graph-svg', id: 'graph.canvas' },
    { sel: '.graph-svg > g > .graph-edge', id: graphEdge, stroke: true },
    { sel: '.graph-svg > g > .graph-edge-weight', id: (el) => `${graphEdge(el)}.weight`, svgText: true },
    { sel: '.graph-svg > g > .graph-edge-label', id: (el) => `${graphEdge(el)}.label`, svgText: true },
    { sel: '.graph-node > .graph-terminal-ring', id: (el) => `${graphNode(el)}.ring`, svg: true },
    { sel: '.graph-node > circle, .graph-node > rect', id: graphNode, svg: true },
    { sel: '.graph-node > .graph-finger', id: (el) => `${graphNode(el)}.finger`, svgText: true },
    { sel: '.graph-node > .graph-order', id: (el) => `${graphNode(el)}.order`, svgText: true },
    { sel: '.graph-node > .graph-node-dist', id: (el) => `${graphNode(el)}.dist`, svgText: true },
    { sel: '.graph-node > text', id: (el) => `${graphNode(el)}.label`, svgText: true },
    { sel: '.graph-panel > .graph-detail', id: 'graph.detail' },
    { sel: '.graph-detail > span', id: 'graph.detail.text', text: true },
    { sel: '.graph-detail > .close-btn', id: 'graph.detail.close', text: true },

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

    // shapes in the heap pane (viz/ShapePanel.tsx)
    { sel: '.memory .shape-panel', id: shapePart('') },
    { sel: '.shape-panel > .shape-head', id: shapePart('.head') },
    { sel: '.shape-panel > .shape-head > span', id: shapePart('.title'), text: true },
    { sel: '.shape-panel > .shape-head > .shape-generic-toggle', id: shapePart('.raw'), text: true },
    { sel: '.shape-panel .shape-node', id: (el) => cellId(el), text: true },
    { sel: '.shape-panel .shape-edges .shape-edge', id: shapeEdge, stroke: true },
    { sel: '.shape-panel .shape-edges .shape-edge-label', id: (el) => { const e = shapeEdge(el.parentElement.querySelector('.shape-edge')); return e && `${e}.label`; }, svgText: true },
    { sel: '.shape-panel > .shape-detail', id: shapePart('.detail') },
    { sel: '.shape-detail > .shape-detail-head > span', id: shapePart('.detail.title'), text: true },
    { sel: '.shape-detail > .shape-detail-head > .close-btn', id: shapePart('.detail.close'), text: true },
    { sel: '.shape-detail > .shape-detail-steps', id: shapePart('.detail.steps'), text: true },

    // priority_queue heap-tree popup (viz/stl/HeapTreeOverlay.tsx); its
    // nodes are cells, heaptree/[i]
    { sel: '.memory .heap-overlay-panel', id: 'heaptree' },
    { sel: '.heap-overlay-panel > .heap-overlay-head', id: 'heaptree.head' },
    { sel: '.heap-overlay-head > .cell-name', id: 'heaptree.title', text: true },
    { sel: '.heap-overlay-head > .heap-badge', id: 'heaptree.badge', text: true },
    { sel: '.heap-overlay-head > .heap-overlay-step', id: 'heaptree.step', text: true },
    { sel: '.heap-overlay-head > .close-btn', id: 'heaptree.close', text: true },
    { sel: '.heap-overlay-panel .heap-edges line', id: indexIn('heaptree.edge', 'line'), stroke: true },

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
    { sel: '.memory .dp-panel > .dp-detail > .close-btn', id: part('detail.close'), text: true },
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
  // The z-index of the outermost stacking context the element sits in, the
  // one whose order the page root decides. A z-index only orders siblings
  // inside its own stacking context: CodeMirror's gutter is z-index 200, but
  // inside .cm-scroller (z-index 0), so the whole editor, gutter included,
  // still paints under the help backdrop (z-index 50). Nested orders are not
  // recorded; ui-diff compares z only across those outermost contexts.
  // Only a positioned element with a z-index counts. Stacking contexts made
  // any other way (a z-index on a static flex item, opacity, transform) are
  // not seen, so a node inside one takes the z of the next counted ancestor.
  function zIndex(el) {
    let z = 0;
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      const cs = getComputedStyle(n);
      if (cs.position !== 'static' && cs.zIndex !== 'auto') z = parseInt(cs.zIndex, 10) || 0;
    }
    return z;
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

  // An SVG shape's stroke as a border: a dash of at most 1 unit is the
  // dotted look, any other dash pattern is dashed.
  function strokeBorder(cs) {
    if (!cs.stroke || cs.stroke === 'none' || transparent(cs.stroke)) return null;
    const width = round(parseFloat(cs.strokeWidth) || 0);
    if (width === 0) return null;
    const dash = cs.strokeDasharray && cs.strokeDasharray !== 'none'
      ? cs.strokeDasharray.split(/[\s,]+/).map(parseFloat) : null;
    return { style: dash ? (dash[0] <= 1 ? 'dotted' : 'dashed') : 'solid', width, color: hex(cs.stroke) };
  }

  // Outlines and box-shadows draw marks the box model leaves out (a DP read
  // ring, a selected row's outline, a breakpoint's bar): each becomes a node
  // of its own after its element's, <id>.outline, <id>.inset (an inset ring,
  // or a bar on the left edge) or <id>.ring (an outer ring). rule.strip(el)
  // may name the left bar instead. Any other shadow fails the capture.
  const SHADOW = /(rgba?\([^)]*\)|#[0-9a-f]+)\s+(-?[\d.]+)px\s+(-?[\d.]+)px\s+(-?[\d.]+)px\s+(-?[\d.]+)px(\s+inset)?/gi;
  function decorations(el, id, r, cs, rule) {
    const out = [];
    const ow = parseFloat(cs.outlineWidth) || 0;
    if (cs.outlineStyle && cs.outlineStyle !== 'none' && ow > 0) {
      const e = (parseFloat(cs.outlineOffset) || 0) + ow;
      out.push({ id: `${id}.outline`, rect: [round(r.left - e), round(r.top - e), round(r.width + 2 * e), round(r.height + 2 * e)],
        border: { style: STYLES[cs.outlineStyle] || 'solid', width: round(ow), color: hex(cs.outlineColor) } });
    }
    if (cs.boxShadow && cs.boxShadow !== 'none') {
      for (const m of cs.boxShadow.matchAll(SHADOW)) {
        const [color, x, y, blur, spread, inset] = [m[1], ...m.slice(2, 6).map(Number), !!m[6]];
        if (transparent(color)) continue;
        if (inset && x > 0 && y === 0 && blur === 0 && spread === 0) {
          const named = rule.strip && rule.strip(el);
          out.push({ id: named || `${id}.inset`, rect: [round(r.left), round(r.top), round(x), round(r.height)], fill: hex(color) });
        } else if (x === 0 && y === 0 && blur === 0 && spread > 0) {
          const rect = inset ? [round(r.left), round(r.top), round(r.width), round(r.height)]
            : [round(r.left - spread), round(r.top - spread), round(r.width + 2 * spread), round(r.height + 2 * spread)];
          out.push({ id: `${id}.${inset ? 'inset' : 'ring'}`, rect, border: { style: 'solid', width: round(spread), color: hex(color) } });
        } else {
          errors.push(`${id}: unsupported box-shadow "${m[0]}" on ${describe(el)}`);
        }
      }
    }
    return out;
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
    let extra = [];
    if (rule.connector || rule.stroke) {
      const dashed = cs.strokeDasharray && cs.strokeDasharray !== 'none';
      node.border = { style: dashed ? 'dashed' : 'solid', width: round(parseFloat(cs.strokeWidth) || 0), color: hex(cs.stroke) };
      if (conn) node.text = conn.text;
    } else if (rule.svg) {
      // An SVG shape: its fill and stroke are its fill and border.
      if (cs.fill && cs.fill !== 'none' && !transparent(cs.fill) && !cs.fill.startsWith('url(')) node.fill = hex(cs.fill);
      const b = strokeBorder(cs);
      if (b) node.border = b;
    } else if (rule.svgText) {
      // SVG text is painted with its fill.
      const text = collapse(el.textContent);
      if (!text) continue;
      node.text = text;
      node.font = { size: round(parseFloat(cs.fontSize)), weight: drawnWeight(parseInt(cs.fontWeight, 10) || 400) };
      node.color = hex(cs.fill);
    } else {
      if (!transparent(cs.backgroundColor)) node.fill = hex(cs.backgroundColor);
      const b = border(cs);
      if (b) node.border = b;
      const wantText = typeof rule.text === 'function' ? rule.text(el) : rule.text;
      const text = wantText ? collapse(el.innerText) : '';
      if (text) {
        // textStyle: the element that actually paints the text, when a child
        // restyles it (the current line number's bold span).
        const ts = rule.textStyle ? getComputedStyle(rule.textStyle(el)) : cs;
        node.text = text;
        node.font = { size: round(parseFloat(ts.fontSize)), weight: drawnWeight(parseInt(ts.fontWeight, 10) || 400) };
        node.color = hex(ts.color);
      }
      extra = decorations(el, id, r, cs, rule);
    }
    const o = opacity(el);
    if (o !== 1) node.opacity = o;
    const z = zIndex(el);
    if (z !== 0) node.z = z;
    nodes.push(node);
    for (const x of extra) {
      if (seen.has(x.id)) { errors.push(`duplicate id ${x.id} for ${describe(el)}`); continue; }
      seen.set(x.id, 1);
      if (o !== 1) x.opacity = o;
      if (z !== 0) x.z = z;
      nodes.push(x);
    }
  }
  // A memory cell no rule could name (a layout this file does not know yet)
  // fails the capture, visible or not: its whole subtree would go unnamed.
  for (const el of document.querySelectorAll('.memory [data-cell-id]')) {
    if (!cellId(el)) errors.push(`no id for memory cell ${describe(el)}`);
  }
  return { nodes, errors: [...new Set(errors)] };
}
