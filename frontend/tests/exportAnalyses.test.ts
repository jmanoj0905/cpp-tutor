// Analysis golden exporter. Maps are emitted as key-sorted [key, value] arrays.
import { describe, it, expect } from "vitest";
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { golden, serialize } from "./analysisReference";
import { exportTraces } from "./exportHelpers";

const outDir = process.env.EXPORT_ANALYSES_DIR;

describe.skipIf(!outDir)("export analysis goldens", () => {
  it("writes one real analysis golden per fixture and extra", () => {
    const dir = resolve(outDir as string);
    mkdirSync(dir, { recursive: true });
    let written = 0;
    for (const { key, code, trace } of exportTraces()) {
      writeFileSync(join(dir, `${key}.json`), serialize(golden(code, trace)));
      written++;
    }
    expect(written).toBeGreaterThan(0);
  }, 120_000);
});

describe("analysis export serialization", () => {
  it("sorts nested maps and sets but preserves ordered lists", () => {
    const map = new Map<string, unknown>([["z", new Map([["b", 2], ["a", 1]])], ["a", 0]]);
    expect(JSON.parse(serialize({ map, set: new Set(["z", "a"]), list: [2, 1] }))).toEqual({
      map: [["a", 0], ["z", [["a", 1], ["b", 2]]]],
      set: ["a", "z"],
      list: [2, 1],
    });
  });
});
