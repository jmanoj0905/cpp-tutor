import { buildCallTree } from "../src/viz/callTree";
import { memoryAt } from "../src/viz/memoryModel";
import { applyShapes, shapeInfoFor } from "../src/viz/shapes";
import { buildGraphScene } from "../src/viz/graph/graphModel";
import { buildHeapLayout } from "../src/viz/stl/heapTree";
import { detectDpTables } from "../src/viz/dp/detect";
import { buildCone } from "../src/viz/dp/cone";
import { buildDpView, collectReadSteps } from "../src/viz/dp/dpModel";
import { allRoots, flattenCells } from "../src/viz/cells";
import type { ExecPoint } from "../src/types/trace";
function byKey(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

export function serialize(value: unknown): string {
  return JSON.stringify(value, (_key, item: unknown) => {
    if (item instanceof Map) return [...item.entries()].sort(([a], [b]) => byKey(a, b));
    if (item instanceof Set) return [...item].sort(byKey);
    return item;
  });
}

export function golden(code: string, trace: ExecPoint[]) {
  const info = shapeInfoFor(trace);
  const lines = code.split("\n");
  const memories = trace.map(memoryAt);
  const steps = memories.map((mem, step) => {
    const shaped = applyShapes(mem, info.confirmed, new Set(), info.selfNames);
    const prev = step ? memories[step - 1] : null;
    // A transient edge endpoint in shortestPathDAG would materialize 82M
    // consecutive ids. Preserve these ranges losslessly in the reference.
    const graph = buildGraphScene(mem, prev, trace, step, "auto", shaped.shapes, 100_000);
    const heapTrees = flattenCells(allRoots(mem))
      .filter((cell) => cell.containerKind === "priority_queue")
      .map((cell) => buildHeapLayout(cell.children ?? []));
    return { shapes: shaped.shapes, graph, heapTrees };
  });
  const candidates = detectDpTables(trace, code);
  const perCandidate = candidates.map((candidate) => ({
    id: candidate.cellId,
    readSteps: collectReadSteps(trace, candidate, lines),
    cone: buildCone(candidate, trace, lines),
    views: trace.map((point, step) =>
      buildDpView(candidate, step, point, memories[step], lines, trace[step - 1] ?? null),
    ),
  }));
  return { callTree: buildCallTree(trace), steps, dp: { candidates, perCandidate } };
}
