#!/usr/bin/env node
// Capture web reference scenes: for each case in tests/ui-parity/cases.json,
// load the built legacy-web frontend with the case's fixture trace, step to the
// case's execution point, apply its state actions, then save a screenshot and a
// scene (tests/ui-parity/web-map.js walks the DOM into logical-id nodes).
//
//   node scripts/ui-parity/capture.cjs [--out DIR] [--cases FILE] [--allow-duplicate-ids] [case-id ...]
//
// Any element web-map.js cannot name (an unnamed memory cell, a connector
// whose ends do not match, an unknown button text, a repeated id) fails the
// case. --allow-duplicate-ids is the one opt-out: repeated ids get ~2, ~3.
//
// Writes DIR/web/<case>.{png,json} and DIR/web-tokens.json. DIR defaults to
// $HOME/.cache/cpp-tutor/ui-parity, which also holds the site/, tool/ and
// fonts/ that scripts/ui-reference.sh prepares (override the location with
// CPP_TUTOR_UI_PARITY_DIR).
//
// Nothing leaves the machine: the site is served from 127.0.0.1, /api/trace is
// answered with the fixture, Google Fonts is answered from fonts/, and every
// other request is aborted. CPP_TUTOR_NO_VENDORED_FONTS=1 blocks the fonts too;
// the capture must then fail with "JetBrains Mono not loaded".
'use strict';
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');

const ROOT = path.resolve(__dirname, '..', '..');
const CACHE = process.env.CPP_TUTOR_UI_PARITY_DIR || path.join(os.homedir(), '.cache/cpp-tutor/ui-parity');
const SITE = path.join(CACHE, 'site');
const TOOL = path.join(CACHE, 'tool');
const FONTS = path.join(CACHE, 'fonts');
const FIXTURES = path.join(ROOT, 'tests/fixtures');
const WEB_MAP = path.join(ROOT, 'tests/ui-parity/web-map.js');
const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const NO_VENDORED_FONTS = process.env.CPP_TUTOR_NO_VENDORED_FONTS === '1';
const SCALE = 2;
const FONT_WEIGHTS = [400, 500, 700];
// The site's persisted settings (legacy-web frontend/src/settings/settings.ts),
// pinned to its defaults except for the case's font size.
const SETTINGS_KEY = 'cpp-tutor:settings';
const SETTINGS_DEFAULTS = { fontSize: 'M', lineNumbers: 'relative', showPasteButton: true, recent: [] };
const FONT_PX = { S: '11px', M: '12px', L: '14px' };

function fail(message) {
  const err = new Error(message);
  err.capture = true;
  throw err;
}

function parseArgs(argv) {
  const opts = { out: CACHE, cases: path.join(ROOT, 'tests/ui-parity/cases.json'), ids: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--out') opts.out = argv[++i];
    else if (a === '--cases') opts.cases = argv[++i];
    else if (a === '--allow-duplicate-ids') opts.allowDuplicateIds = true;
    else if (a.startsWith('-')) fail(`unknown option ${a}`);
    else opts.ids.push(a);
  }
  return opts;
}

const MIME = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.png': 'image/png',
  '.svg': 'image/svg+xml', '.json': 'application/json', '.woff2': 'font/woff2', '.ico': 'image/x-icon',
};

function serve(dir) {
  const server = http.createServer((req, res) => {
    const rel = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    let file = path.join(dir, rel);
    if (!file.startsWith(dir) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
      file = path.join(dir, 'index.html');
    }
    res.writeHead(200, { 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream' });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => server.listen(0, '127.0.0.1', () => resolve(server)));
}

function loadFixture(name) {
  const data = JSON.parse(fs.readFileSync(path.join(FIXTURES, `${name}.json`), 'utf8'));
  if (!data.code) data.code = fs.readFileSync(path.join(FIXTURES, `${name}.cpp`), 'utf8');
  return data;
}

// The step index of `at` in this trace: the occurrence-th point with that
// (line, event), counting from 1.
function resolveStep(c, data) {
  let seen = 0;
  for (let i = 0; i < data.trace.length; i++) {
    const p = data.trace[i];
    if (p.line === c.at.line && p.event === c.at.event && ++seen === c.at.occurrence) return i;
  }
  fail(`${c.id}: ${JSON.stringify(c.at)} not in ${c.fixture} (${seen} matching points)`);
}

// "Mod+K" -> ["Meta", "k"] on macOS; key names as puppeteer spells them.
function chord(spec) {
  const names = {
    mod: process.platform === 'darwin' ? 'Meta' : 'Control', cmd: 'Meta', meta: 'Meta',
    ctrl: 'Control', control: 'Control', shift: 'Shift', alt: 'Alt', option: 'Alt',
    esc: 'Escape', escape: 'Escape', enter: 'Enter', return: 'Enter', tab: 'Tab', space: ' ',
    left: 'ArrowLeft', right: 'ArrowRight', up: 'ArrowUp', down: 'ArrowDown',
    home: 'Home', end: 'End', backspace: 'Backspace', delete: 'Delete',
  };
  // "Mod++" names the plus key itself.
  const parts = spec.endsWith('++') ? [...spec.slice(0, -2).split('+'), '+'] : spec.split('+');
  return parts.map((part) => names[part.toLowerCase()] || (/^[A-Za-z]$/.test(part) ? part.toLowerCase() : part));
}

async function press(page, spec) {
  const keys = chord(spec);
  for (const k of keys.slice(0, -1)) await page.keyboard.down(k);
  await page.keyboard.press(keys[keys.length - 1]);
  for (const k of keys.slice(0, -1).reverse()) await page.keyboard.up(k);
}

// No caret blink, transitions or animations: a capture is a still frame.
const STILL_CSS = '*, *::before, *::after { caret-color: transparent !important; transition: none !important; animation: none !important; }';

const frames = (page) => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));

async function walk(page, src, code, opts = {}) {
  const r = await page.evaluate(`${src}\n;uiParityWalk(${JSON.stringify({ code, allowDuplicateIds: !!opts.allowDuplicateIds })});`);
  if (r.errors.length) fail(`${opts.case}: ${r.errors.length} element(s) could not be captured:\n  ${r.errors.join('\n  ')}`);
  return r.nodes;
}

// Wait until two walks a couple of frames apart agree (connectors and the
// ResizeObserver redraw one frame late), rather than sleeping a fixed time.
async function stableNodes(page, src, code, opts) {
  let last = JSON.stringify(await walk(page, src, code, opts));
  for (let i = 0; i < 20; i++) {
    await frames(page);
    const nodes = await walk(page, src, code, opts);
    const now = JSON.stringify(nodes);
    if (now === last) return nodes;
    last = now;
  }
  fail(`${opts.case}: the page never settled`);
}

// Drop focus left by a click or key (focus rings), unless it sits in a text
// input: a palette or help search box keeps focus, its caret hidden by STILL_CSS.
async function blurUnlessTyping(page) {
  await page.evaluate(() => {
    const el = document.activeElement;
    if (!el || el === document.body) return;
    const typing = el.matches('textarea, [contenteditable="true"], input:not([type]), input[type="text"], input[type="search"]');
    if (!typing && el.blur) el.blur();
  });
}

// JetBrains Mono must come from the site's own stylesheet: document.fonts.check
// is true when no face for the family exists at all, and a locally installed
// copy satisfies it, so also require a loaded FontFace of that family (which
// only the stylesheet's @font-face rules create) for every weight.
async function assertFonts(page) {
  const state = await page.evaluate(async (weights) => {
    await document.fonts.ready;
    await Promise.all(weights.map((w) => document.fonts.load(`${w} 12px "JetBrains Mono"`).catch(() => [])));
    await document.fonts.ready;
    const faces = [...document.fonts].filter((f) => f.family.replace(/["']/g, '') === 'JetBrains Mono');
    return {
      check: document.fonts.check('12px "JetBrains Mono"'),
      loaded: weights.filter((w) => faces.some((f) => String(f.weight) === String(w) && f.status === 'loaded')),
      faces: faces.length,
    };
  }, FONT_WEIGHTS);
  const missing = FONT_WEIGHTS.filter((w) => !state.loaded.includes(w));
  if (!state.check || missing.length) {
    fail(`JetBrains Mono not loaded (check=${state.check}, faces=${state.faces}, missing weights ${missing.join(', ') || 'none'})`);
  }
}

async function captureTokens(page) {
  return page.evaluate(() => {
    const names = new Set();
    const visit = (rules) => {
      for (const rule of rules) {
        if (rule.cssRules && !rule.selectorText) visit(rule.cssRules);
        if (rule.selectorText && rule.selectorText.split(',').some((s) => s.trim() === ':root')) {
          // The build's CSS minifier adds --lightningcss-* switches of its own.
          for (const prop of rule.style) if (prop.startsWith('--') && !prop.startsWith('--lightningcss-')) names.add(prop);
        }
      }
    };
    for (const sheet of document.styleSheets) {
      try { visit(sheet.cssRules); } catch { /* cross-origin sheet (Google Fonts) */ }
    }
    const cs = getComputedStyle(document.documentElement);
    const out = {};
    for (const n of [...names].sort()) out[n] = cs.getPropertyValue(n).trim();
    return out;
  });
}

async function captureCase(browser, origin, c, outDir, mapSrc, opts) {
  const walkOpts = { case: c.id, allowDuplicateIds: opts.allowDuplicateIds };
  const data = loadFixture(c.fixture);
  const page = await browser.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e.message));
  try {
    const [w, h] = c.window;
    await page.setViewport({ width: w, height: h, deviceScaleFactor: SCALE });
    const settings = { ...SETTINGS_DEFAULTS, fontSize: c.fontSize };
    // The same storage the site reads, plus what its settings.apply() does:
    // eb2aa6b never mounts the settings, so the property is the only effect.
    await page.evaluateOnNewDocument((key, value, px) => {
      try { localStorage.setItem(key, value); } catch { /* storage disabled */ }
      const apply = () => document.documentElement.style.setProperty('--data-font-size', px);
      if (document.documentElement) apply();
      else document.addEventListener('DOMContentLoaded', apply, { once: true });
    }, SETTINGS_KEY, JSON.stringify(settings), FONT_PX[c.fontSize]);

    let traced = false;
    await page.setRequestInterception(true);
    page.on('request', (req) => {
      const url = new URL(req.url());
      const cors = { 'Access-Control-Allow-Origin': '*' };
      if (url.pathname.endsWith('/api/trace')) {
        if (req.method() === 'OPTIONS') {
          return req.respond({ status: 204, headers: { ...cors, 'Access-Control-Allow-Methods': 'POST, OPTIONS', 'Access-Control-Allow-Headers': 'content-type' } });
        }
        traced = true;
        return req.respond({ status: 200, contentType: 'application/json', headers: cors, body: JSON.stringify(data) });
      }
      if (url.origin === origin) return req.continue();
      if (!NO_VENDORED_FONTS && url.hostname === 'fonts.googleapis.com' && url.pathname === '/css2') {
        return req.respond({ status: 200, contentType: 'text/css', headers: cors, body: fs.readFileSync(path.join(FONTS, 'css2.css')) });
      }
      if (!NO_VENDORED_FONTS && url.hostname === 'fonts.gstatic.com') {
        const file = path.join(FONTS, 'gstatic', url.pathname);
        if (file.startsWith(path.join(FONTS, 'gstatic')) && fs.existsSync(file)) {
          return req.respond({ status: 200, contentType: 'font/woff2', headers: cors, body: fs.readFileSync(file) });
        }
      }
      return req.abort('blockedbyclient');
    });

    const hash = `#code=${Buffer.from(data.code, 'utf8').toString('base64url')}&run=1`;
    await page.goto(`${origin}/${hash}`, { waitUntil: 'load' });
    if (c.at === null) {
      await page.waitForSelector('pre.error', { timeout: 15000 });
      const shown = await page.$eval('pre.error', (el) => el.textContent || '');
      if (data.message && !shown.includes(data.message)) fail(`${c.id}: compile error not shown: ${shown}`);
    } else {
      await page.waitForFunction(() => /^Step 1 of /.test(document.querySelector('.counter')?.textContent?.trim() || ''), { timeout: 15000 })
        .catch(() => fail(`${c.id}: trace never loaded (intercepted=${traced})`));
    }
    await assertFonts(page);
    await page.addStyleTag({ content: STILL_CSS });

    if (c.at !== null) {
      const step = resolveStep(c, data);
      const expected = `Step ${step + 1} of ${data.trace.length}`;
      // Keys go to window (legacy-web shortcuts/keymap.ts): Home = first,
      // ArrowRight = next. They are ignored while an editable has focus.
      await page.evaluate(() => document.activeElement && document.activeElement.blur && document.activeElement.blur());
      await page.keyboard.press('Home');
      for (let i = 0; i < step; i++) await page.keyboard.press('ArrowRight');
      await page.waitForFunction((want) => document.querySelector('.counter')?.textContent?.trim() === want, { timeout: 10000 }, expected)
        .catch(async () => fail(`${c.id}: wanted "${expected}", counter says "${await page.$eval('.counter', (el) => el.textContent.trim())}"`));
      const marked = await page.evaluate(() => {
        // A UB step marks its line with the error cross instead of the arrow.
        const arrow = document.querySelector('.codepanel .exec-arrow.red, .codepanel .error-marker');
        if (!arrow) return null;
        const y = arrow.getBoundingClientRect().top + arrow.getBoundingClientRect().height / 2;
        const lines = [...document.querySelectorAll('.codepanel .cm-content > .cm-line')];
        const at = lines.findIndex((l) => { const r = l.getBoundingClientRect(); return y >= r.top && y < r.bottom; });
        return at < 0 ? null : at + 1;
      });
      // The editor never scrolls to the current line, so the marker is not
      // rendered when that line is far below the fold; the counter decides then.
      if (marked !== null && marked !== c.at.line) fail(`${c.id}: next-line marker on line ${marked}, expected ${c.at.line}`);
    }

    for (const action of c.state || []) {
      if (action.key !== undefined) {
        await press(page, action.key);
      } else if (action.click !== undefined) {
        const nodes = await stableNodes(page, mapSrc, data.code, walkOpts);
        const node = nodes.find((n) => n.id === action.click);
        if (!node) fail(`${c.id}: no node ${action.click} to click`);
        const [x, y, nw, nh] = node.rect;
        await page.mouse.click(x + nw / 2, y + nh / 2);
        // Park the pointer on the topbar's left padding, which has no hover style.
        await page.mouse.move(0, 0);
      } else if (action.drag !== undefined) {
        // Press on the node's centre, move by (dx, dy) in small steps, release:
        // how a divider is dragged.
        const { id, dx = 0, dy = 0 } = action.drag;
        const nodes = await stableNodes(page, mapSrc, data.code, walkOpts);
        const node = nodes.find((n) => n.id === id);
        if (!node) fail(`${c.id}: no node ${id} to drag`);
        const [x, y, nw, nh] = node.rect;
        const [cx, cy] = [x + nw / 2, y + nh / 2];
        await page.mouse.move(cx, cy);
        await page.mouse.down();
        await page.mouse.move(cx + dx, cy + dy, { steps: 10 });
        await page.mouse.up();
        await page.mouse.move(0, 0);
      } else {
        fail(`${c.id}: unknown action ${JSON.stringify(action)}`);
      }
      await frames(page);
    }

    await blurUnlessTyping(page);
    await page.evaluate(() => document.fonts.ready);
    const nodes = await stableNodes(page, mapSrc, data.code, walkOpts);
    if (pageErrors.length) fail(`${c.id}: page error: ${pageErrors.join('; ')}`);
    await page.screenshot({ path: path.join(outDir, 'web', `${c.id}.png`) });
    const after = await walk(page, mapSrc, data.code, walkOpts);
    if (JSON.stringify(after) !== JSON.stringify(nodes)) fail(`${c.id}: the page changed while the screenshot was taken`);
    const scene = { case: c.id, window: c.window, scale: SCALE, nodes };
    fs.writeFileSync(path.join(outDir, 'web', `${c.id}.json`), `${JSON.stringify(scene, null, 1)}\n`);
    const tokens = await captureTokens(page);
    return { nodes: nodes.length, tokens };
  } finally {
    await page.close();
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const all = JSON.parse(fs.readFileSync(opts.cases, 'utf8'));
  for (const id of opts.ids) if (!all.some((c) => c.id === id)) fail(`no case ${id} in ${opts.cases}`);
  const cases = opts.ids.length ? all.filter((c) => opts.ids.includes(c.id)) : all;
  for (const need of [path.join(SITE, 'index.html'), path.join(TOOL, 'node_modules/puppeteer-core'), path.join(FONTS, 'css2.css')]) {
    if (!fs.existsSync(need)) fail(`missing ${need}; run scripts/ui-reference.sh first`);
  }
  const puppeteer = require(path.join(TOOL, 'node_modules/puppeteer-core'));
  const mapSrc = fs.readFileSync(WEB_MAP, 'utf8');
  fs.mkdirSync(path.join(opts.out, 'web'), { recursive: true });

  const server = await serve(SITE);
  const origin = `http://127.0.0.1:${server.address().port}`;
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'ui-parity-chrome-'));
  const browser = await puppeteer.launch({
    executablePath: CHROME,
    headless: true,
    userDataDir: profile,
    args: ['--no-first-run', '--no-default-browser-check', '--disable-dev-shm-usage'],
  });
  try {
    let tokens = null;
    for (const c of cases) {
      const r = await captureCase(browser, origin, c, opts.out, mapSrc, opts).catch((err) => {
        if (err.capture) throw err;
        fail(`${c.id}: capture crashed: ${err && err.stack ? err.stack : err}`);
      });
      tokens = tokens || r.tokens;
      console.log(`${c.id}: ${r.nodes} nodes`);
    }
    if (tokens) fs.writeFileSync(path.join(opts.out, 'web-tokens.json'), `${JSON.stringify(tokens, null, 2)}\n`);
  } finally {
    await browser.close();
    server.close();
    fs.rmSync(profile, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err && err.capture ? err.message : `capture failed unexpectedly: ${err && err.stack ? err.stack : err}`);
  process.exit(1);
});
