// Diagnostic cross-check only. The release gate uses independent web traces.
import { describe, it, expect, vi } from "vitest";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { golden, serialize } from "./analysisReference";
import type { NormalizedMemory } from "../src/viz/memoryModel";
import type { ExecPoint } from "../src/types/trace";

interface Row extends ExecPoint {
  memory: NormalizedMemory;
  frames: { frame_id: string; func: string }[];
}
vi.mock("../src/viz/memoryModel", async (load) => ({
  ...await load<typeof import("../src/viz/memoryModel")>(),
  memoryAt: (point: Row) => point.memory,
}));

const dir = process.env.ANALYSIS_REPLAY_DIR;
describe.skipIf(!dir)("same-recording analysis replay", () => {
  it("compares all five analyses on identical decoded steps", () => {
    const inputs = join(dir!, "analysis-inputs");
    const out = join(dir!, "ts-replay");
    mkdirSync(out, { recursive: true });
    const mismatches: string[] = [];
    const files = readdirSync(inputs).filter((f) => f.endsWith(".json"));
    // One input per web golden (compare-web.sh puts `goldens/` beside
    // `engine/`), so a new fixture needs no edit here.
    const goldens = readdirSync(join(dir!, "..", "goldens")).filter((f) => f.endsWith(".json"));
    expect(files.sort()).toEqual(goldens.sort());
    let compared = 0;
    for (const file of files) {
      const input: { source: string; params: string[][][]; trace: { steps: Row[] } } =
        JSON.parse(readFileSync(join(inputs, file), "utf8"));
      const steps = input.trace.steps;
      if (!input.params.length) {
        expect(steps).toHaveLength(1);
        expect(steps[0].event).toBe("uncaught_exception");
        continue;
      }
      for (const [i, row] of steps.entries()) {
        row.stack_to_render = row.memory.frames.map((f, depth) => ({
          frame_id: row.frames[depth].frame_id,
          func_name: f.name,
          param_names: input.params[i]?.[depth] ?? [],
          ordered_varnames: f.cells.map((c) => c.name),
          encoded_locals: Object.fromEntries(f.cells.map((c) => [c.name, c.rawValue])),
        }));
      }
      const result = golden(input.source, steps);
      writeFileSync(join(out, file), serialize(result));
      const rust = JSON.parse(readFileSync(join(dir!, "analyses", file), "utf8"));
      const sections = {
        calls: result.callTree, dp: result.dp,
        shapes: result.steps.map((x) => x.shapes),
        graph: result.steps.map((x) => x.graph),
        heap: result.steps.map((x) => x.heapTrees),
      };
      for (const [name, value] of Object.entries(sections)) {
        compared++;
        const expected = JSON.parse(serialize(value));
        try { expect(rust[name]).toEqual(expected); }
        catch { mismatches.push(file + " " + name); }
      }
    }
    expect(compared).toBe(380);
    expect(mismatches).toEqual([]);
  }, 180_000);
});
