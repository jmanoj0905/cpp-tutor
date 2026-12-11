import { describe, it, expect } from "vitest";
import { normalizeMemory } from "../../src/viz/memoryModel";
import { parseTraceJson } from "../../src/api/client";
import type { ExecPoint, Trace } from "../../src/types/trace";
// Import as raw text and parse through parseTraceJson: vector<bool> packs its
// bits into 64-bit _Bit_type words that exceed Number.MAX_SAFE_INTEGER, so a
// plain JSON import would corrupt them exactly as fetch().json() would.
import raw from "../fixtures/stl/vector-bool.json?raw";

const fixture = parseTraceJson(raw) as Trace;

// First step at line 9: all three vectors are constructed and the heap word
// buffers are populated.
function lastStepWithLocals(): ExecPoint {
  const steps = fixture.trace as ExecPoint[];
  return steps.find(
    (s) => s.line === 9 && (s.stack_to_render as any)?.[0]?.encoded_locals?.big,
  )!;
}

describe("vector<bool> decoder", () => {
  it("decodes a single-word vector with per-element true/false values", () => {
    const m = normalizeMemory(lastStepWithLocals());
    const test = m.frames[0].cells.find((c) => c.name === "test")!;
    expect(test.containerKind).toBe("vector");
    expect(test.length).toBe(10);
    expect(test.displayValue).toBe("vector<bool> · 10");
    const values = test.children!.map((c) => c.displayValue);
    expect(values).toEqual([
      "false", "false", "false", "true", "false",
      "false", "false", "false", "false", "false",
    ]);
    expect(test.children![0].type).toBe("bool");
  });

  it("decodes a multi-word vector spanning two _Bit_type words", () => {
    const m = normalizeMemory(lastStepWithLocals());
    const big = m.frames[0].cells.find((c) => c.name === "big")!;
    expect(big.length).toBe(70);
    const values = big.children!.map((c) => c.displayValue);
    expect(values[64]).toBe("true");
    expect(values[65]).toBe("false");
    expect(values.filter((v) => v === "false")).toEqual(["false"]);
  });

  it("decodes an empty vector<bool> as an empty container", () => {
    const m = normalizeMemory(lastStepWithLocals());
    const empty = m.frames[0].cells.find((c) => c.name === "empty_v")!;
    expect(empty.containerKind).toBe("vector");
    expect(empty.length).toBe(0);
    expect(empty.displayValue).toBe("vector<bool> · 0");
  });

  it("consumes the bit-word heap buffers so they are hidden from Heap", () => {
    const m = normalizeMemory(lastStepWithLocals());
    expect(m.heap).toEqual([]);
  });

  it("renders ? placeholders when the tracer omits the word values", () => {
    // The GCC 4.8 tracer sometimes snapshotted big's buffer as a childless
    // C_ARRAY; the GCC 13 one no longer does, so build that state from the
    // line-9 step: same pointers, word buffer emptied.
    const step = structuredClone(lastStepWithLocals());
    const bigLocal = JSON.stringify((step.stack_to_render as any)[0].encoded_locals.big);
    const bigBuf = Object.keys(step.heap).find((a) => bigLocal.includes(`"${a}"`))!;
    step.heap[bigBuf] = ["C_ARRAY", bigBuf];
    const m = normalizeMemory(step);
    const big = m.frames[0].cells.find((c) => c.name === "big")!;
    expect(big.length).toBe(70);
    expect(big.children![0].displayValue).toBe("?");
  });
});

// An unconstructed vector<bool> holds stale stack bytes, which GCC 13 leaves
// defined: _M_p values that are garbage but look like pointers. Size comes from
// (finish._M_p - start._M_p) * 64, so a garbage finish asked for trillions of
// cells and ran the test worker out of memory. A size the word buffer can't
// back is not a vector we can show.
describe("vector<bool> decoder on garbage iterators", () => {
  it("bails instead of materialising a size the buffer cannot hold", () => {
    const iter = (addr: string, p: string, off: number) =>
      ["C_STRUCT", addr, "_Bit_iterator", ["<anon_field>", ["C_STRUCT", addr, "_Bit_iterator_base",
        ["_M_p", ["C_DATA", addr, "pointer", p]], ["_M_offset", ["C_DATA", addr, "unsigned int", off]]]]];
    const point: ExecPoint = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {},
      heap: { "0x4E53080": ["C_ARRAY", "0x4E53080", ["C_DATA", "0x4E53080", "_Bit_type", 8]] } as any,
      stack_to_render: [{
        unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
        ordered_varnames: ["v"],
        encoded_locals: {
          v: ["C_STRUCT", "0x10", "vector<bool, std::allocator<bool> >",
            ["_M_impl", ["C_STRUCT", "0x10", "_Bvector_impl",
              ["_M_start", iter("0x10", "0x4E53080", 0)],
              ["_M_finish", iter("0x20", "0x7FFF00000000", 3)]]]],
        },
      }] as any,
    };
    const v = normalizeMemory(point).frames[0].cells.find((c) => c.name === "v")!;
    expect(v.containerKind).not.toBe("vector");
  });

  it("bails on a garbage size even when the buffer snapshot is childless", () => {
    const point = garbagePoint(["C_ARRAY", "0x4E53080"]);
    const v = normalizeMemory(point).frames[0].cells.find((c) => c.name === "v")!;
    expect(v.containerKind).not.toBe("vector");
  });
});

function garbagePoint(buffer: unknown[]): ExecPoint {
  const iter = (addr: string, p: string, off: number) =>
    ["C_STRUCT", addr, "_Bit_iterator", ["<anon_field>", ["C_STRUCT", addr, "_Bit_iterator_base",
      ["_M_p", ["C_DATA", addr, "pointer", p]], ["_M_offset", ["C_DATA", addr, "unsigned int", off]]]]];
  return {
    line: 1, event: "step_line", func_name: "main", stdout: "",
    ordered_globals: [], globals: {},
    heap: { "0x4E53080": buffer } as any,
    stack_to_render: [{
      unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
      ordered_varnames: ["v"],
      encoded_locals: {
        v: ["C_STRUCT", "0x10", "vector<bool, std::allocator<bool> >",
          ["_M_impl", ["C_STRUCT", "0x10", "_Bvector_impl",
            ["_M_start", iter("0x10", "0x4E53080", 0)],
            ["_M_finish", iter("0x20", "0x7FFF00000000", 3)],
            ["_M_end_of_storage", ["C_DATA", "0x30", "pointer", "0x4E53088"]]]]],
      },
    }] as any,
  };
}
