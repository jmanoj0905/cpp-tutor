// Golden export for the Rust engine's equivalence gates (`cpp-tutor gate`).
// Skipped unless EXPORT_VISUAL_DIR is set:
//
//   EXPORT_VISUAL_DIR=$HOME/.cache/cpp-tutor/goldens \
//   EXTRAS_DIR=$HOME/.cache/cpp-tutor/extras \
//   OVERRIDES_DIR=/path/to/tests/equivalence/overrides npx vitest run tests/exportVisual.test.ts
//
// OVERRIDES_DIR (optional): a `<group>__<name>.json` (or `.json.gz`) there
// replaces that fixture's trace (same `{ code, trace }` shape). It holds
// fresh old-pipeline traces for fixtures the GCC 13 regeneration missed
// (recursion/subsets-vec is a GCC 4.8-era trace), so the gate's goldens are
// reproducible from a clean cache without touching the fixtures.
//
// Writes <dir>/<group>__<name>.json for every fixture with `code` and `trace`
// (root-level fixtures are group `root`), and <dir>/extras__<name>.json for
// every $EXTRAS_DIR/<name>.json. Each golden is
// { steps: [{ line, event, func_name, frames: [{func, frame_id}], stdout,
//   returns, error, label, memory }] } with memory = normalizeMemory(point).
import { describe, it, expect } from "vitest";
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { normalizeMemory } from "../src/viz/memoryModel";
import type { ExecPoint } from "../src/types/trace";
import { exportTraces } from "./exportHelpers";

const outDir = process.env.EXPORT_VISUAL_DIR;

const LABELS = new Set(["instruction_limit_reached", "infinite_loop_detected"]);

interface OptFrame {
  func_name?: string;
  frame_id?: string;
  encoded_locals?: Record<string, unknown>;
}

function golden(trace: ExecPoint[]) {
  return {
    steps: trace.map((p) => {
      const stack = (p.stack_to_render ?? []) as OptFrame[];
      return {
        line: p.line,
        event: p.event,
        func_name: p.func_name ?? null,
        frames: stack.map((f) => ({ func: f.func_name ?? null, frame_id: f.frame_id ?? null })),
        stdout: p.stdout ?? "",
        returns: stack.flatMap((f, depth) =>
          f.encoded_locals && "__return__" in f.encoded_locals
            ? [{ depth, value: f.encoded_locals.__return__ }]
            : [],
        ),
        error: p.exception_msg ? p.exception_msg : null,
        label: LABELS.has(p.event) ? p.event : null,
        memory: normalizeMemory(p),
      };
    }),
  };
}

describe.skipIf(!outDir)("export visual goldens", () => {
  it("writes one golden per fixture and extra", () => {
    const dir = resolve(outDir as string);
    mkdirSync(dir, { recursive: true });
    let written = 0;
    for (const { key, trace } of exportTraces()) {
      writeFileSync(join(dir, `${key}.json`), JSON.stringify(golden(trace)));
      written++;
    }
    expect(written).toBeGreaterThan(0);
  }, 120_000);
});
