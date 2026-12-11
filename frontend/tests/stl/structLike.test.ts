import { describe, it, expect } from "vitest";
import { findCellById, normalizeMemory } from "../../src/viz/memoryModel";
import { allRoots } from "../../src/viz/cells";
import sharedFixture from "../fixtures/stl/sharedptr.json";
import { lastLiveStep } from "../shapeHelpers";
import type { ExecPoint } from "../../src/types/trace";
import fixture from "../fixtures/stl/structlike.json";
import smartFixture from "../fixtures/stl/smartptr.json";

const last = (name: string): ExecPoint => {
  const steps = (fixture as any).trace as ExecPoint[];
  return [...steps].reverse().find((s) => (s.stack_to_render as any)?.[0]?.encoded_locals?.[name])!;
};

// ------------------------------------------------------------------ helpers
/** Minimal ExecPoint carrying one stack local. Heap is optional. */
function oneLocalStep(
  name: string,
  rawValue: unknown,
  heap: Record<string, unknown> = {},
): ExecPoint {
  return {
    line: 1,
    event: "step_line",
    func_name: "main",
    ordered_globals: [],
    globals: {},
    stdout: "",
    heap,
    stack_to_render: [
      {
        func_name: "main",
        unique_hash: "main_1",
        ordered_varnames: [name],
        encoded_locals: { [name]: rawValue },
      },
    ],
  };
}

describe("struct-like decoders", () => {
  it("decodes std::pair", () => {
    const pr = normalizeMemory(last("pr")).frames[0].cells.find((c) => c.name === "pr")!;
    expect(pr.containerKind).toBe("pair");
    expect(pr.displayValue).toBe("(3, 4)");
  });

  // The GCC 4.8 tracer emitted only _Head_base<0ul> (element 0) for a tuple,
  // so the decoder fell back to a struct (untraceable -> struct fallback).
  // The GCC 13 tracer keeps every _Tuple_impl base (repeated <anon_field>s
  // survive post-processing), so the whole tuple is recoverable.
  it("decodes a fully traced std::tuple", () => {
    const tp = normalizeMemory(last("tp")).frames[0].cells.find((c) => c.name === "tp")!;
    expect(tp.containerKind).toBe("tuple");
    expect(tp.children?.map((c) => c.displayValue)).toEqual(["1", "2", "3"]);
  });

  it("decodes std::bitset as binary string", () => {
    const bs = normalizeMemory(last("bs")).frames[0].cells.find((c) => c.name === "bs")!;
    expect(bs.containerKind).toBe("bitset");
    // bitset<8>(5) → 00000101
    expect(bs.displayValue).toBe("00000101");
  });

  // ---------------------------------------------------------------- smart pointers
  // The Valgrind 3.11 tracer crashed on any program using std::shared_ptr, so
  // the shared_ptr/weak_ptr decoders were first covered synthetically (below).
  // stl/sharedptr is the real-trace coverage the 3.28 tracer makes possible.

  it("decodes unique_ptr as a reference to its pointee (real fixture)", () => {
    const steps = (smartFixture as any).trace as ExecPoint[];
    // Last step before main's closing brace (line 6): ~unique_ptr nulls it.
    const step = lastLiveStep(steps, "up", 6);
    expect(step).toBeDefined();
    const m = normalizeMemory(step);
    const up = m.frames[0].cells.find((c) => c.name === "up")!;
    expect(up.kind).toBe("reference");
    expect(up.containerKind).toBe("unique_ptr");
    // Link drawn to the heap pointee
    expect(m.links.some((l) => l.fromName === "up")).toBe(true);
  });

  it("decodes shared_ptr as a reference to its pointee with a refcount note (synthetic)", () => {
    // Synthetic ExecPoint — shared_ptr crashes Valgrind 3.11.0 so no real fixture.
    // Structure mirrors libstdc++ shared_ptr: _M_ptr (pointee) + _M_refcount._M_use_count.
    const step = oneLocalStep(
      "sp",
      [
        "C_STRUCT",
        "0x200",
        "shared_ptr<int>",
        ["_M_ptr", ["C_DATA", "0x200", "pointer", "0x100"]],
        [
          "_M_refcount",
          [
            "C_STRUCT",
            "0x208",
            "_Sp_counted_base<(__gnu_cxx::_Lock_policy)2>",
            ["_M_use_count", ["C_DATA", "0x20c", "int", 1]],
            ["_M_weak_count", ["C_DATA", "0x210", "int", 1]],
          ],
        ],
      ],
      {
        "0x100": ["C_ARRAY", "0x100", ["C_DATA", "0x100", "int", 42]],
      },
    );
    const m = normalizeMemory(step);
    const sp = m.frames[0].cells.find((c) => c.name === "sp")!;
    expect(sp.kind).toBe("reference");
    expect(sp.containerKind).toBe("shared_ptr");
    expect(sp.note).toMatch(/use_count/);
    // Link drawn to the heap pointee
    expect(m.links.some((l) => l.fromName === "sp")).toBe(true);
  });

  it("decodes weak_ptr as a reference to its pointee (synthetic)", () => {
    // Same libstdc++ layout as shared_ptr but use_count is irrelevant for weak_ptr.
    const step = oneLocalStep(
      "wp",
      [
        "C_STRUCT",
        "0x300",
        "weak_ptr<int>",
        ["_M_ptr", ["C_DATA", "0x300", "pointer", "0x100"]],
        ["_M_refcount", ["C_STRUCT", "0x308", "_Weak_count", []]],
      ],
      {
        "0x100": ["C_ARRAY", "0x100", ["C_DATA", "0x100", "int", 42]],
      },
    );
    const m = normalizeMemory(step);
    const wp = m.frames[0].cells.find((c) => c.name === "wp")!;
    expect(wp.kind).toBe("reference");
    expect(wp.containerKind).toBe("weak_ptr");
    expect(wp.note).toBe("weak (non-owning)");
    // Link drawn to the heap pointee
    expect(m.links.some((l) => l.fromName === "wp")).toBe(true);
  });

  describe("shared_ptr / weak_ptr (real trace)", () => {
    // make_shared<int>(7) shared by sp and sp2, observed by wp; line 7 is
    // `return r;`, before the destructors run.
    const step = lastLiveStep((sharedFixture as any).trace as ExecPoint[], "wp", 8);
    const m = normalizeMemory(step);
    const cell = (name: string) => m.frames[0].cells.find((c) => c.name === name)!;
    const pointee = (name: string) => {
      const link = m.links.find((l) => l.fromName === name);
      return link ? findCellById(allRoots(m), link.toId) : undefined;
    };

    it.each(["sp", "sp2"])("decodes %s as a shared_ptr reference to the managed int", (name) => {
      expect(cell(name).kind).toBe("reference");
      expect(cell(name).containerKind).toBe("shared_ptr");
      expect(pointee(name)?.displayValue).toBe("7");
    });

    it("decodes wp as a weak_ptr reference to the same int", () => {
      expect(cell("wp").kind).toBe("reference");
      expect(cell("wp").containerKind).toBe("weak_ptr");
      expect(pointee("wp")?.displayValue).toBe("7");
    });
  });
});
