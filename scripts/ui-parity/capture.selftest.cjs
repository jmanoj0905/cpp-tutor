#!/usr/bin/env node
// Self-test for capture.cjs: captures two cases into a scratch directory and
// checks the scenes, then checks that a run without the vendored fonts (and
// with Google Fonts blocked) refuses to capture.
//
//   node scripts/ui-parity/capture.selftest.cjs
//
// Needs the built site and the puppeteer-core tool that scripts/ui-reference.sh
// keeps under $HOME/.cache/cpp-tutor/ui-parity/.
'use strict';
const { spawnSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const CAPTURE = path.join(__dirname, 'capture.cjs');
const CASES = ['stl-node-containers', 'dp-compile-error'];
// The site's stylesheet puts all data and chrome text at 11-13px. Two families
// sit outside that range on purpose and are named here so nothing else can:
// the CodeMirror editor (14px: code lines, gutters, fold markers and the
// compile-error cross, which has no size of its own) and the
// 10px captions (`.cell-type` tags and bento member names).
const DATA_SIZES = new Set([11, 12, 13]);
const EDITOR_14 = /^code\.((line|gutter|fold)\[\d+\]|marker\.error)$/;
const CAPTION_10 = /\/(type|label)$/;

let failures = 0;
function check(ok, message) {
  if (ok) return;
  failures++;
  console.error(`FAIL: ${message}`);
}

function run(out, env) {
  return spawnSync(process.execPath, [CAPTURE, '--out', out, ...CASES], {
    env: { ...process.env, ...env },
    encoding: 'utf8',
    timeout: 300000,
  });
}

const out = fs.mkdtempSync(path.join(os.tmpdir(), 'ui-parity-selftest-'));
try {
  const good = run(out, {});
  process.stderr.write(good.stderr || '');
  check(good.status === 0, `capture exited ${good.status}${good.error ? ` (${good.error.message})` : ''}`);

  for (const id of CASES) {
    const file = path.join(out, 'web', `${id}.json`);
    if (!fs.existsSync(file)) {
      check(false, `${id}: no scene at ${file}`);
      continue;
    }
    check(fs.existsSync(path.join(out, 'web', `${id}.png`)), `${id}: no screenshot`);
    const scene = JSON.parse(fs.readFileSync(file, 'utf8'));
    const ids = new Set(scene.nodes.map((n) => n.id));
    check(scene.case === id, `${id}: scene.case is ${scene.case}`);
    check(scene.nodes.length > 20, `${id}: only ${scene.nodes.length} nodes`);
    check(ids.size === scene.nodes.length, `${id}: duplicate node ids`);
    const required = id === 'stl-node-containers'
      ? ['topbar', 'vcr.next', 'code.line[1]']
      : ['topbar', 'code.line[1]', 'error'];
    for (const want of required) check(ids.has(want), `${id}: no node ${want}`);
    if (id === 'stl-node-containers') {
      check([...ids].some((n) => n.startsWith('frame[0:main]/')), `${id}: no frame[0:main]/... node`);
    }
    for (const n of scene.nodes) {
      if (n.font) check([400, 500, 700].includes(n.font.weight), `${id}: ${n.id} has font weight ${n.font.weight}, not a loaded face`);
      if (n.text === undefined) continue;
      const size = n.font && n.font.size;
      const ok = DATA_SIZES.has(size)
        || (size === 14 && EDITOR_14.test(n.id))
        || (size === 10 && CAPTION_10.test(n.id));
      check(ok, `${id}: ${n.id} has text at font size ${size}`);
    }
  }
  check(fs.existsSync(path.join(out, 'web-tokens.json')), 'no web-tokens.json');

  const blocked = run(path.join(out, 'blocked'), { CPP_TUTOR_NO_VENDORED_FONTS: '1' });
  check(blocked.status !== 0, 'capture without fonts exited 0');
  check(/JetBrains Mono not loaded/.test(blocked.stderr || ''),
    `capture without fonts did not say "JetBrains Mono not loaded": ${(blocked.stderr || '').trim().slice(-300)}`);
} finally {
  fs.rmSync(out, { recursive: true, force: true });
}

if (failures) {
  console.error(`capture self-test: ${failures} failure(s)`);
  process.exit(1);
}
console.log('capture self-test: ok');
