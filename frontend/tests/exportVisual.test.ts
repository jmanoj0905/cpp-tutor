// Golden export for the Rust engine's equivalence gates (`cpp-tutor gate`).
// Skipped unless EXPORT_VISUAL_DIR is set:
//
//   EXPORT_VISUAL_DIR=$HOME/.cache/cpp-tutor/goldens \
//   EXTRAS_DIR=$HOME/.cache/cpp-tutor/extras \
//   OVERRIDES_DIR=../tracer/equivalence/overrides npx vitest run tests/exportVisual.test.ts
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
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, join, relative, resolve } from "node:path";
import { gunzipSync } from "node:zlib";
import { normalizeMemory } from "../src/viz/memoryModel";
import type { ExecPoint } from "../src/types/trace";

const outDir = process.env.EXPORT_VISUAL_DIR;
const extrasDir = process.env.EXTRAS_DIR;
const overridesDir = process.env.OVERRIDES_DIR;

/** `<dir>/<key>.json` or `<dir>/<key>.json.gz`, parsed, if present. */
function override(key: string): unknown | undefined {
  if (!overridesDir) return undefined;
  const dir = resolve(overridesDir);
  for (const [file, gz] of [[`${key}.json`, false], [`${key}.json.gz`, true]] as const) {
    const p = join(dir, file);
    try {
      statSync(p);
    } catch {
      continue;
    }
    const raw = readFileSync(p);
    return JSON.parse((gz ? gunzipSync(raw) : raw).toString("utf8"));
  }
  return undefined;
}
const LABELS = new Set(["instruction_limit_reached", "infinite_loop_detected"]);

interface OptFrame {
  func_name?: string;
  frame_id?: string;
  encoded_locals?: Record<string, unknown>;
}

function jsonFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((e) => {
    const p = join(dir, e);
    if (statSync(p).isDirectory()) return jsonFiles(p);
    return e.endsWith(".json") ? [p] : [];
  });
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
    const fixtures = resolve("tests/fixtures");
    const sources: [string, string][] = jsonFiles(fixtures).map((p) => {
      const rel = relative(fixtures, p).replace(/\.json$/, "").split("/");
      const name = rel.pop() as string;
      return [`${rel.length ? rel.join("_") : "root"}__${name}`, p];
    });
    if (extrasDir) {
      for (const p of jsonFiles(resolve(extrasDir))) {
        sources.push([`extras__${basename(p, ".json")}`, p]);
      }
    }
    let written = 0;
    for (const [key, p] of sources) {
      const data = override(key) ?? JSON.parse(readFileSync(p, "utf8"));
      if (typeof data?.code !== "string" || !Array.isArray(data?.trace)) continue;
      writeFileSync(join(dir, `${key}.json`), JSON.stringify(golden(data.trace)));
      written++;
    }
    expect(written).toBeGreaterThan(0);
  }, 120_000);
});
