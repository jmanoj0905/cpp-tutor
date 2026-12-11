import { describe, it, expect } from "vitest";
import { normalizeMemory } from "../../src/viz/memoryModel";
import type { ExecPoint } from "../../src/types/trace";
import fixture from "../fixtures/stl/string-array.json";
import sso from "../fixtures/stl/sso-string.json";
import { changedCellIds } from "../../src/viz/memoryDiff";

function lastWith(name: string): ExecPoint {
  const steps = (fixture as any).trace as ExecPoint[];
  return [...steps].reverse().find(
    (s) => (s.stack_to_render as any)?.[0]?.encoded_locals?.[name],
  )!;
}

describe("contiguous decoders", () => {
  it("decodes std::string contents", () => {
    const m = normalizeMemory(lastWith("s"));
    const s = m.frames[0].cells.find((c) => c.name === "s")!;
    expect(s.kind).toBe("container");
    expect(s.containerKind).toBe("string");
    expect(s.displayValue).toContain("hello world");
  });
  it("hides std::string internals when the backing pointer is unavailable", () => {
    const point: ExecPoint = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {}, heap: {},
      stack_to_render: [{
        unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
        ordered_varnames: ["s"],
        encoded_locals: {
          s: ["C_STRUCT", "0x20", "string",
            ["_M_dataplus", ["C_STRUCT", "0x20", "_Alloc_hider",
              ["_M_p", ["C_DATA", "0x20", "pointer", "<UNALLOCATED>"]]]]],
        },
      }] as any,
    };
    const s = normalizeMemory(point).frames[0].cells.find((c) => c.name === "s")!;
    expect(s.kind).toBe("container");
    expect(s.containerKind).toBe("string");
    expect(s.displayValue).toBe("string · ?");
    expect(s.children).toEqual([]);
  });
  it("renders an empty COW string as \"\" not unknown", () => {
    // libstdc++ COW ABI: every empty string shares the static _S_empty_rep, so
    // _M_p is a valid pointer that resolves to no heap buffer. That is empty,
    // not unknown.
    const point: ExecPoint = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {}, heap: {},
      stack_to_render: [{
        unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
        ordered_varnames: ["s"],
        encoded_locals: {
          s: ["C_STRUCT", "0x20", "string",
            ["_M_dataplus", ["C_STRUCT", "0x20", "_Alloc_hider",
              ["_M_p", ["C_DATA", "0x20", "pointer", "0x49821B0"]]]]],
        },
      }] as any,
    };
    const s = normalizeMemory(point).frames[0].cells.find((c) => c.name === "s")!;
    expect(s.containerKind).toBe("string");
    expect(s.displayValue).toBe('""');
    expect(s.children).toEqual([]);
  });
  it("decodes std::array elements", () => {
    const m = normalizeMemory(lastWith("a"));
    const a = m.frames[0].cells.find((c) => c.name === "a")!;
    expect(a.containerKind).toBe("array");
    expect(a.children?.map((c) => c.displayValue)).toEqual(["7", "8", "9"]);
  });

  describe("SSO strings (libstdc++ >= 5: chars in _M_local_buf)", () => {
    const steps = (sso as any).trace as ExecPoint[];
    const cellAt = (step: ExecPoint, name: string) =>
      normalizeMemory(step).frames[0].cells.find((c) => c.name === name)!;
    const lastStep = steps[steps.length - 2]; // before main's closing brace
    // first step where s has been appended to, and the step just before it
    const appended = steps.findIndex((st) => cellAt(st, "s").displayValue === '"hi!"');

    it("renders the empty string as \"\" with no children", () => {
      const e = cellAt(lastStep, "e");
      expect(e.containerKind).toBe("string");
      expect(e.displayValue).toBe('""');
      expect(e.children ?? []).toHaveLength(0);
    });

    it("decodes a short string from _M_local_buf", () => {
      expect(appended).toBeGreaterThan(0);
      expect(cellAt(steps[appended - 1], "s").displayValue).toBe('"hi"');
      expect(cellAt(steps[appended], "s").displayValue).toBe('"hi!"');
    });

    it("highlights only the appended char when an SSO string grows", () => {
      const before = normalizeMemory(steps[appended - 1]);
      const after = normalizeMemory(steps[appended]);
      const s = after.frames[0].cells.find((c) => c.name === "s")!;
      const changed = [...changedCellIds(before, after)].filter((id) => id.startsWith(s.id));
      expect(changed).toEqual([`${s.id}-2`]);
    });

    it("decodes a long string from its heap buffer", () => {
      expect(cellAt(lastStep, "l").displayValue).toBe('"this string is longer than sso"');
    });
  });
});
