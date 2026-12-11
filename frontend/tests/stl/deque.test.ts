import { describe, it, expect } from "vitest";
import { normalizeMemory } from "../../src/viz/memoryModel";
import type { ExecPoint } from "../../src/types/trace";
import fixture from "../fixtures/stl/deque.json";
import treeSame from "../fixtures/graph/tree-same.json";
import { lastLiveStep, stepWhere } from "../shapeHelpers";

describe("deque decoder", () => {
  it("decodes elements front-to-back", () => {
    const steps = (fixture as any).trace as ExecPoint[];
    const step = lastLiveStep(steps, "d", 6); // before main's closing brace
    const d = normalizeMemory(step).frames[0].cells.find((c) => c.name === "d")!;
    expect(d.containerKind).toBe("deque");
    expect(d.children?.map((c) => c.displayValue)).toEqual(["0", "1", "2"]);
  });
});


// An unconstructed deque (a local before its declaration runs) holds stale
// stack bytes; under GCC 13 those are defined, so its iterators decode as
// garbage pointers. The middle-chunk walk must stay inside the map array the
// snapshot actually holds instead of stepping 8 bytes at a time towards a
// garbage _M_node (0x8000000000000004 here), which never finishes.
describe("deque decoder on an unconstructed queue", () => {
  it("terminates on graph/tree-same's buildTree before `queue q` runs", () => {
    const steps = (treeSame as any).trace as ExecPoint[];
    const i = stepWhere(steps, (p) => {
      const top = (p.stack_to_render as any)?.[0];
      return top?.func_name?.startsWith("buildTree")
        && JSON.stringify(top.encoded_locals?.q ?? "").includes("0x8000000000000004");
    });
    expect(i).toBeGreaterThanOrEqual(0);
    const q = normalizeMemory(steps[i]).frames[0].cells.find((c) => c.name === "q")!;
    expect(q.length ?? 0).toBeLessThan(1000);
  });
});
