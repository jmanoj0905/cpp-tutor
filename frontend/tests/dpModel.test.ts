import { describe, expect, it } from "vitest";
import climbBottomup from "./fixtures/dp/climb-bottomup.json";
import climbTopdown from "./fixtures/dp/climb-topdown.json";
import gridPaths from "./fixtures/dp/grid-paths.json";
import coinChange from "./fixtures/dp/coin-change.json";
import type { Trace } from "../src/types/trace";
import { normalizeMemory } from "../src/viz/memoryModel";
import { detectDpTables } from "../src/viz/dp/detect";
import { buildDpView, collectReadSteps, fillOrder, intEnv, readCounts } from "../src/viz/dp/dpModel";

const t = climbBottomup as Trace;
const codeLines = t.code.split("\n");
const [cand] = detectDpTables(t.trace, t.code);

const viewAt = (step: number) =>
  buildDpView(cand, step, t.trace[step], normalizeMemory(t.trace[step]), codeLines);

describe("buildDpView", () => {
  it("exposes the step it was built for, so read heat can respect execution time", () => {
    expect(viewAt(5).step).toBe(5);
  });

  it("before first write: all cells ghosts (writeStep null), no currentWrite", () => {
    const v = viewAt(0);
    expect(v.cells).toHaveLength(7);
    expect(v.cells.every((c) => c.writeStep === null)).toBe(true);
    expect(v.currentWrite).toBeNull();
  });

  it("at a recorded write step: currentWrite set, that cell's writeStep === step", () => {
    const w = cand.writes.find((w) => w.coord[0] === 4)!;
    const v = viewAt(w.step);
    expect(v.currentWrite).toEqual([4]);
    expect(v.cells[4].writeStep).toBe(w.step);
    expect(v.cells[3].writeStep).not.toBeNull(); // earlier write persists
  });

  it("on the recurrence line with i in scope: reads are [i-1] and [i-2]", () => {
    // find a step whose executing line is the recurrence and i is an int local
    const step = t.trace.findIndex((p) => {
      const env = intEnv(p);
      const i = env.get("i");
      return i !== undefined && i >= 2 &&
        (codeLines[p.line - 1] ?? "").includes("dp[i - 1]");
    });
    expect(step).toBeGreaterThan(0);
    const v = viewAt(step);
    const i = intEnv(t.trace[step]).get("i")!;
    expect(v.reads.map((r) => r.coord)).toContainEqual([i - 1]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([i - 2]);
  });

  it("on the recurrence line about to execute: write target coord is absent from reads", () => {
    // Bug: detect.ts records a write as visible one step AFTER the line that
    // performed it executes, so at the step where `dp[i] = dp[i-1]+dp[i-2];`
    // is about to run, `currentWrite` is still null for THIS step (the write
    // shows up next step). The naive currentWrite-based exclusion in
    // buildDpView never fires here, so dp[i] (the write target) leaked into
    // `reads` alongside the real operand reads dp[i-1] and dp[i-2].
    const step = t.trace.findIndex((p) => {
      const env = intEnv(p);
      const i = env.get("i");
      return i !== undefined && i >= 2 &&
        (codeLines[p.line - 1] ?? "").includes("dp[i - 1]");
    });
    expect(step).toBeGreaterThan(0);
    const v = viewAt(step);
    const i = intEnv(t.trace[step]).get("i")!;
    expect(v.reads.map((r) => r.coord)).not.toContainEqual([i]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([i - 1]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([i - 2]);
  });

  it("at a write-landing step, with prevPoint supplied: reads reflect the operands that produced the write (arrows can render)", () => {
    // Bug (task-8b): reads was always resolved from the CURRENT point's line,
    // but by the step a write lands (currentWrite set), execution has already
    // moved past the recurrence line to whatever runs next — so reads was
    // always empty exactly when currentWrite was set, and DpTablePanel's
    // arrows (which require currentWrite && reads.length > 0) never rendered.
    // Fix: resolve reads from the PREVIOUS point's line/locals — the state at
    // the moment the write was actually computed — when a write just landed.
    const w = cand.writes.find((w) => w.coord[0] === 4)!;
    const prev = t.trace[w.step - 1];
    const v = buildDpView(cand, w.step, t.trace[w.step], normalizeMemory(t.trace[w.step]), codeLines, prev);
    expect(v.currentWrite).toEqual([4]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([3]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([2]);
    expect(v.reads.map((r) => r.coord)).not.toContainEqual([4]);
  });

  it("final step: all dp cells written, values present", () => {
    // The true last trace index is a "return" event: `dp` has already gone
    // out of scope (main's encoded_locals collapses to just `__return__`),
    // so buildDpView — deliberately stateless, given only this step's point
    // and mem — has nothing to read there. Use the last step where `dp` is
    // still an in-scope local, which is where the fully-computed table is
    // actually observable.
    let last = t.trace.length - 1;
    for (let s = t.trace.length - 1; s >= 0; s--) {
      const top = t.trace[s].stack_to_render.at(-1) as
        | { encoded_locals?: Record<string, unknown> } | undefined;
      if (top?.encoded_locals && cand.name in top.encoded_locals) { last = s; break; }
    }
    const v = viewAt(last);
    expect(v.cells.filter((c) => c.writeStep !== null).length).toBeGreaterThanOrEqual(5);
    expect(v.cells[6].value).toBe("13"); // fib-style climb(6)
  });
});

describe("buildDpView: top-down/recursive table (climb-topdown fixture)", () => {
  // Round 2 fix regression: detect.ts records a recursive/top-down write's
  // coord many steps after the assignment line that produced it executes
  // (the write isn't visible until the recursive calls on the RHS unwind),
  // so neither the currentWrite- nor the "step + 1"-based exclusion in
  // buildDpView can catch the write target here. The structural
  // isAssignmentLhs check must exclude it independent of write-visibility
  // timing.
  const td = climbTopdown as Trace;
  const tdCodeLines = td.code.split("\n");
  const [tdCand] = detectDpTables(td.trace, td.code);

  const tdViewAt = (step: number) =>
    buildDpView(tdCand, step, td.trace[step], normalizeMemory(td.trace[step]), tdCodeLines);

  it("at step 8 (n=6, memo[n] = solve(...) + solve(...) about to execute): write target [6] absent from reads", () => {
    const step = 8;
    const env = intEnv(td.trace[step]);
    const n = env.get("n");
    expect(n).toBe(6);
    expect(tdCodeLines[td.trace[step].line - 1]).toContain("memo[n] = solve(n - 1, memo) + solve(n - 2, memo);");
    const v = tdViewAt(step);
    expect(v.reads.map((r) => r.coord)).not.toContainEqual([6]);
  });

  // `if (memo[n] != -1) return memo[n];` — the memo lookup itself. Whether it
  // finds a value is the whole difference between a memo hit and the
  // recursion descending again, so the read carries that as a flag.
  it("a read of a memo slot the recurrence has not filled is a miss", () => {
    const v = tdViewAt(7);
    expect(v.reads.map((r) => r.coord)).toContainEqual([6]);
    expect(v.reads.every((r) => r.hit)).toBe(false);
  });

  it("a read of the same slot once the recurrence has filled it is a hit", () => {
    const v = tdViewAt(63);
    expect(v.reads.map((r) => r.coord)).toContainEqual([2]);
    expect(v.reads.every((r) => r.hit)).toBe(true);
  });
});

describe("buildDpView: 2D table (grid-paths fixture)", () => {
  const g = gridPaths as Trace;
  const gCodeLines = g.code.split("\n");
  const [gCand] = detectDpTables(g.trace, g.code);

  const gViewAt = (step: number) =>
    buildDpView(gCand, step, g.trace[step], normalizeMemory(g.trace[step]), gCodeLines);

  it("row-major full dims: 3x4 grid produces 12 cells, indexed [r*4+c]", () => {
    const v = gViewAt(0);
    expect(v.cells).toHaveLength(12);
    expect(v.cells[0].coord).toEqual([0, 0]);
    expect(v.cells[3].coord).toEqual([0, 3]);
    expect(v.cells[4].coord).toEqual([1, 0]);
    expect(v.cells[11].coord).toEqual([2, 3]);
  });

  it("on the recurrence line about to execute: write target [i,j] absent from reads, operands [i-1,j] and [i,j-1] present", () => {
    // step 5: i=1, j=1, about to run `dp[i][j] = dp[i - 1][j] + dp[i][j - 1];`
    // The write for [1,1] becomes visible next step, not this one — same
    // detect.ts off-by-one-step behavior as the 1D case, exercised here
    // through the 2D leafAt/cells path.
    const step = g.trace.findIndex((p) => {
      const env = intEnv(p);
      const i = env.get("i");
      const j = env.get("j");
      return i !== undefined && j !== undefined && i >= 1 && j >= 1 &&
        (gCodeLines[p.line - 1] ?? "").includes("dp[i - 1][j]");
    });
    expect(step).toBeGreaterThan(0);
    const v = gViewAt(step);
    const env = intEnv(g.trace[step]);
    const i = env.get("i")!;
    const j = env.get("j")!;
    expect(v.reads.map((r) => r.coord)).not.toContainEqual([i, j]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([i - 1, j]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([i, j - 1]);
  });

  it("at a write-landing step, with prevPoint supplied: reads reflect up+left operands (arrows can render)", () => {
    // Same task-8b fix, exercised on the 2D coord path.
    const w = gCand.writes.find((w) => w.coord.length === 2 && w.coord[0] >= 1 && w.coord[1] >= 1)!;
    const prev = g.trace[w.step - 1];
    const v = buildDpView(gCand, w.step, g.trace[w.step], normalizeMemory(g.trace[w.step]), gCodeLines, prev);
    const [i, j] = w.coord;
    expect(v.currentWrite).toEqual([i, j]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([i - 1, j]);
    expect(v.reads.map((r) => r.coord)).toContainEqual([i, j - 1]);
    expect(v.reads.map((r) => r.coord)).not.toContainEqual([i, j]);
  });

  it("final step: all dp cells written, corner value present", () => {
    let last = g.trace.length - 1;
    for (let s = g.trace.length - 1; s >= 0; s--) {
      const top = g.trace[s].stack_to_render.at(-1) as
        | { encoded_locals?: Record<string, unknown> } | undefined;
      if (top?.encoded_locals && gCand.name in top.encoded_locals) { last = s; break; }
    }
    const v = gViewAt(last);
    expect(v.cells.filter((c) => c.writeStep !== null).length).toBeGreaterThanOrEqual(10);
    expect(v.cells[11].value).not.toBe("?");
  });
});

describe("fillOrder", () => {
  const cell = (coord: number[], writeStep: number | null) =>
    ({ coord, id: coord.join(","), value: "1", writeStep });

  it("ranks written cells by write step, 1-based, ignoring the unwritten ones", () => {
    const cells = [cell([0], 8), cell([1], 3), cell([2], null)];
    expect(fillOrder(cells)).toEqual(new Map([["1", 1], ["0", 2]]));
  });

  it("gives cells written on the same step the same rank", () => {
    const cells = [cell([0], 3), cell([1], 3), cell([2], 9)];
    expect(fillOrder(cells)).toEqual(new Map([["0", 1], ["1", 1], ["2", 2]]));
  });
});

describe("readCounts", () => {
  it("counts only the reads at or before the given step", () => {
    const log = new Map([["2", [5, 9, 14]], ["3", [20]]]);
    expect(readCounts(log, 9)).toEqual(new Map([["2", 2]]));
  });

  it("omits coords with no reads yet rather than mapping them to zero", () => {
    const log = new Map([["2", [5]], ["3", [20]]]);
    expect(readCounts(log, 4).size).toBe(0);
  });
});

describe("collectReadSteps", () => {
  it("climb-bottomup: coord \"2\" is read (dp[2] is read when computing dp[3] and dp[4])", () => {
    const log = collectReadSteps(t.trace, cand, codeLines);
    const steps = log.get("2");
    expect(steps).toBeDefined();
    expect(steps!.length).toBeGreaterThan(0);
  });

  it("climb-bottomup: coord \"4\" is read later (computing dp[5], dp[6]) but its own write step is excluded", () => {
    const log = collectReadSteps(t.trace, cand, codeLines);
    const writeStep4 = cand.writes.find((w) => w.coord[0] === 4)!.step;
    const steps = log.get("4");
    expect(steps).toBeDefined();
    expect(steps!.length).toBeGreaterThan(0);
    expect(steps).not.toContain(writeStep4);
  });
});

// dp[a] = dp[a - coins[k]] + 1 — the operand index is itself a subscript of a
// second array. Before array-aware index evaluation these steps resolved no
// reads at all, so coin change (and knapsack, same shape) drew zero arrows.
describe("buildDpView: index expressions that subscript another array (coin-change fixture)", () => {
  const cc = coinChange as Trace;
  const ccCodeLines = cc.code.split("\n");
  const [ccCand] = detectDpTables(cc.trace, cc.code);
  const ccViewAt = (step: number) =>
    buildDpView(ccCand, step, cc.trace[step], normalizeMemory(cc.trace[step]),
                ccCodeLines, cc.trace[step - 1] ?? null);
  // The step showing the write to dp[a] made with loop index k (the write is
  // visible at w.step; the statement ran on the point before it).
  const kAt = (step: number) =>
    ((cc.trace[step]?.stack_to_render as any)?.[0]?.encoded_locals?.k ?? [])[3];
  const writeStep = (a: number, k: number) => {
    const w = ccCand.writes.find((w) => w.coord[0] === a && kAt(w.step - 1) === k);
    if (!w) throw new Error(`no write to dp[${a}] with k=${k}`);
    return w.step;
  };

  it("at the a=8, k=2 write: reads resolve to dp[8 - coins[2]] = dp[4]", () => {
    const v = ccViewAt(writeStep(8, 2));
    expect(v.currentWrite).toEqual([8]);
    expect(v.reads.map((r) => r.coord)).toEqual([[4]]);
  });

  it("at the a=3, k=1 write: reads resolve to dp[3 - coins[1]] = dp[0]", () => {
    const v = ccViewAt(writeStep(3, 1));
    expect(v.currentWrite).toEqual([3]);
    expect(v.reads.map((r) => r.coord)).toEqual([[0]]);
  });

  it("collectReadSteps logs the coords reached through the inner subscript", () => {
    const log = collectReadSteps(cc.trace, ccCand, ccCodeLines);
    expect(log.get("4")).toBeDefined();
    expect(log.get("4")!.length).toBeGreaterThan(0);
  });
});
