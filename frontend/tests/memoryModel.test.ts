import { lastLiveStep } from "./shapeHelpers";
import structuredBindings from "./fixtures/cpp17/structured-bindings.json";
import { describe, expect, it } from "vitest";
import { collectionDepth, decodeMemoryValue, normalizeMemory, gridShape, findCellById, dimmedLinkSources } from "../src/viz/memoryModel";
import type { ExecPoint } from "../src/types/trace";
import type { NormalizedCell } from "../src/viz/memoryModel";
import vectorTrace from "./fixtures/vector-trace.json";

// vector<int> with 3 elements living in a heap C_ARRAY at 0x9000.
// element addresses: [0]=0x9000, [1]=0x9004, [2]=0x9008.
function vectorPoint(): ExecPoint {
  const elem = (addr: string, val: number) => ["C_DATA", addr, "int", val];
  return {
    line: 1, event: "step_line", func_name: "main", stdout: "",
    ordered_globals: [], globals: {},
    heap: {
      "0x9000": ["C_ARRAY", "0x9000", elem("0x9000", 10), elem("0x9004", 20), elem("0x9008", 30)],
    },
    stack_to_render: [{
      func_name: "main", frame_id: "f1", unique_hash: "f1",
      ordered_varnames: ["v", "p", "it"],
      encoded_locals: {
        v: ["C_STRUCT", "0x100", "std::vector<int>",
          ["_M_impl", ["C_STRUCT", "0x100", "impl",
            ["_M_start", ["C_DATA", "0x100", "int*", "0x9000"]],
            ["_M_finish", ["C_DATA", "0x108", "int*", "0x900c"]]]]],
        p: ["C_DATA", "0x200", "int*", "0x9004"],
        it: ["C_STRUCT", "0x300", "__gnu_cxx::__normal_iterator<int*, std::vector<int> >",
          ["_M_current", ["C_DATA", "0x300", "int*", "0x9008"]]],
      },
    }],
  } as unknown as ExecPoint;
}

describe("pointer/iterator into a container", () => {
  it("resolves a raw pointer &v[1] to the [1] element cell", () => {
    const m = normalizeMemory(vectorPoint());
    const v = m.frames[0].cells.find((c) => c.name === "v")!;
    const elem1 = v.children!.find((c) => c.name === "[1]")!;
    const link = m.links.find((l) => l.fromName === "p")!;
    expect(link).toBeDefined();
    expect(link.toId).toBe(elem1.id);
  });
  it("resolves an iterator to the [2] element cell", () => {
    const m = normalizeMemory(vectorPoint());
    const v = m.frames[0].cells.find((c) => c.name === "v")!;
    const elem2 = v.children!.find((c) => c.name === "[2]")!;
    const link = m.links.find((l) => l.fromName === "it")!;
    expect(link).toBeDefined();
    expect(link.toId).toBe(elem2.id);
  });
});

// Two-frame recursion: main calls f; both hold a pointer into the heap node.
function recursionPoint(frames: number): ExecPoint {
  const stack = Array.from({ length: frames }, (_, i) => ({
    unique_hash: `f_${i}`,
    frame_id: `0x${i}`,
    func_name: i === 0 ? "main" : "f",
    ordered_varnames: ["node"],
    encoded_locals: { node: ["C_DATA", `0x1${i}`, "int *", ["REF", "0x100"]] },
  }));
  return {
    line: 1, event: "step_line", func_name: "f", stdout: "",
    ordered_globals: ["gp"],
    globals: { gp: ["C_DATA", "0x30", "int *", ["REF", "0x100"]] },
    heap: { "0x100": ["C_DATA", "0x100", "int", 7] },
    stack_to_render: stack,
  } as unknown as ExecPoint;
}

describe("dimmedLinkSources", () => {
  it("returns an empty set for a single frame", () => {
    const m = normalizeMemory(recursionPoint(1));
    expect(dimmedLinkSources(m).size).toBe(0);
  });

  it("dims the older frame's link source but not the active frame's", () => {
    const m = normalizeMemory(recursionPoint(3));
    const dim = dimmedLinkSources(m);
    const active = m.frames[m.frames.length - 1];
    const older = m.frames.slice(0, -1);
    for (const f of older) {
      const src = f.cells.find((c) => c.name === "node")!;
      expect(dim.has(src.id)).toBe(true);
    }
    const activeSrc = active.cells.find((c) => c.name === "node")!;
    expect(dim.has(activeSrc.id)).toBe(false);
  });

  it("never dims a globals-origin link", () => {
    const m = normalizeMemory(recursionPoint(3));
    const dim = dimmedLinkSources(m);
    const gp = m.globals.find((c) => c.name === "gp")!;
    expect(dim.has(gp.id)).toBe(false);
  });
});

const point: ExecPoint = {
  line: 6,
  event: "step_line",
  func_name: "main",
  stdout: "",
  ordered_globals: ["gp"],
  globals: {
    gp: ["C_DATA", "0x30", "int *", ["REF", "0x100"]],
  },
  heap: {
    "0x100": ["C_DATA", "0x100", "int", 7],
  },
  stack_to_render: [
    {
      unique_hash: "main_0x1",
      frame_id: "0x1",
      func_name: "main",
      ordered_varnames: ["x", "p", "missing", "items"],
      encoded_locals: {
        x: ["C_DATA", "0x10", "int", 41],
        p: ["C_DATA", "0x18", "int *", ["REF", "0x100"]],
        missing: ["REF", "0x999"],
        items: [
          "C_ARRAY",
          "0x40",
          ["C_DATA", "0x40", "int", 1],
          ["C_DATA", "0x44", "int", 2],
        ],
      },
    },
  ],
};

describe("memoryModel", () => {
  it("decodes scalar C_DATA values", () => {
    expect(decodeMemoryValue(["C_DATA", "0x10", "int", 41], "x", "stack", "frame-1")).toMatchObject({
      name: "x",
      source: "stack",
      kind: "scalar",
      address: "0x10",
      type: "int",
      displayValue: "41",
    });
  });

  it("decodes C_DATA references and bare REF values", () => {
    expect(decodeMemoryValue(["C_DATA", "0x18", "int *", ["REF", "0x100"]], "p", "stack", "frame-1")).toMatchObject({
      kind: "reference",
      displayValue: "-> 0x100",
      targetAddress: "0x100",
    });

    expect(decodeMemoryValue(["REF", "0x999"], "missing", "stack", "frame-1")).toMatchObject({
      kind: "reference",
      displayValue: "-> 0x999",
      targetAddress: "0x999",
    });
  });

  it("decodes arrays recursively with indexed children", () => {
    const cell = decodeMemoryValue(
      ["C_ARRAY", "0x40", ["C_DATA", "0x40", "int", 1], ["C_DATA", "0x44", "int", 2]],
      "items", "stack", "frame-1",
    );
    expect(cell).toMatchObject({ kind: "array", address: "0x40", length: 2, displayValue: "int[2]" });
    expect(cell.children?.map((c) => [c.name, c.displayValue])).toEqual([["[0]", "1"], ["[1]", "2"]]);
  });

  it("decodes flat multidimensional arrays into nested indexed slices", () => {
    const cell = decodeMemoryValue(
      [
        "C_MULTIDIMENSIONAL_ARRAY", "0x40", [2, 2, 2],
        ["C_DATA", "0x40", "int", 1], ["C_DATA", "0x44", "int", 2],
        ["C_DATA", "0x48", "int", 3], ["C_DATA", "0x4c", "int", 4],
        ["C_DATA", "0x50", "int", 5], ["C_DATA", "0x54", "int", 6],
        ["C_DATA", "0x58", "int", 7], ["C_DATA", "0x5c", "int", 8],
      ],
      "cube", "stack", "frame-1",
    );
    expect(collectionDepth(cell)).toBe(3);
    expect(cell.children?.map((c) => [c.name, c.displayValue])).toEqual([
      ["[0]", "array[2][2]"],
      ["[1]", "array[2][2]"],
    ]);
    expect(cell.children?.[0].children?.[1].children?.map((c) => c.displayValue)).toEqual(["3", "4"]);
  });

  it("decodes structs recursively with named member children", () => {
    const cell = decodeMemoryValue(
      ["C_STRUCT", "0x50", "Point", ["x", ["C_DATA", "0x50", "int", 3]], ["y", ["C_DATA", "0x54", "int", 4]]],
      "pt", "stack", "frame-1",
    );
    expect(cell).toMatchObject({ kind: "struct", address: "0x50", type: "Point", displayValue: "Point" });
    expect(cell.children?.map((c) => [c.name, c.displayValue])).toEqual([["x", "3"], ["y", "4"]]);
  });

  it("derives links from nested struct members and heap-to-heap", () => {
    const nestedPoint: ExecPoint = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {},
      heap: {
        "0xA0": ["C_STRUCT", "0xA0", "Node",
          ["next", ["C_DATA", "0xA8", "Node *", ["REF", "0xB0"]]]],
        "0xB0": ["C_DATA", "0xB0", "int", 9],
      },
      stack_to_render: [{
        unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
        ordered_varnames: ["root"],
        encoded_locals: {
          root: ["C_STRUCT", "0x10", "Wrap",
            ["ptr", ["C_DATA", "0x10", "Node *", ["REF", "0xA0"]]]],
        },
      }] as any,
    };
    const memory = normalizeMemory(nestedPoint);
    const targets = memory.links.map((l) => [l.fromName, l.targetAddress]);
    expect(targets).toContainEqual(["ptr", "0xA0"]);
    expect(targets).toContainEqual(["next", "0xB0"]);
  });

  it("hides empty untyped heap arrays (freed node remnants at destructor steps)", () => {
    // Mid-destruction, the tracer loses the typed view of not-yet-freed
    // container nodes and emits bare ["C_ARRAY", addr] heap entries with no
    // elements. They carry no information and must not render in Heap.
    const dtorPoint: ExecPoint = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {},
      heap: {
        "0x4B92200": ["C_ARRAY", "0x4B92200"],
        "0x100": ["C_DATA", "0x100", "int", 7],
      },
      stack_to_render: [{
        unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
        ordered_varnames: [], encoded_locals: {},
      }] as any,
    };
    const memory = normalizeMemory(dtorPoint);
    expect(memory.heap.map((c) => c.address)).toEqual(["0x100"]);
  });

  it("decodes std::vector with size from pointer arithmetic and inlined elements", () => {
    // Real trace captured from the patched Valgrind backend. The last step
    // before main's closing brace (line 10) holds all three pushed elements.
    const steps = (vectorTrace as any).trace as ExecPoint[];
    const step = lastLiveStep(steps, "v", 10);
    const memory = normalizeMemory(step);
    const v = memory.frames[0].cells.find((c) => c.name === "v")!;
    expect(v.kind).toBe("container");
    expect(v.containerKind).toBe("vector");
    expect(v.length).toBe(3);
    expect(v.elementType).toBe("int");
    expect(v.children?.map((c) => c.displayValue)).toEqual(["10", "20", "30"]);
    // The heap element buffer was inlined into the vector and removed from the
    // standalone heap section.
    expect(memory.heap).toHaveLength(0);
  });

  it("computes vector size from buffer length when arithmetic is unavailable", () => {
    const point: ExecPoint = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {},
      heap: { "0x9000": ["C_ARRAY", "0x9000", ["C_DATA", "0x9000", "int", 7]] },
      stack_to_render: [{
        unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
        ordered_varnames: ["v"],
        encoded_locals: {
          v: ["C_STRUCT", "0x10", "std::vector<int>",
            ["_M_start",  ["C_DATA", "0x10", "pointer", ["REF", "0x9000"]]],
            ["_M_finish", ["C_DATA", "0x18", "pointer", ["REF", "0x9004"]]]],
        },
      }] as any,
    };
    const v = normalizeMemory(point).frames[0].cells.find((c) => c.name === "v")!;
    expect(v.kind).toBe("container");
    expect(v.containerKind).toBe("vector");
    expect(v.length).toBe(1);
    expect(v.children?.map((c) => c.displayValue)).toEqual(["7"]);
  });

  it("resolves pointers to stack/global variables (real-backend shape), not just heap", () => {
    const pt: ExecPoint = {
      line: 3, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: ["g"],
      globals: { g: ["C_DATA", "0x600", "int", 99] },
      heap: {},
      stack_to_render: [{
        unique_hash: "main_0x1", frame_id: "0x1", func_name: "main",
        ordered_varnames: ["a", "p", "pg"],
        encoded_locals: {
          a: ["C_DATA", "0xFFF000B38", "int", 7],
          p: ["C_DATA", "0xFFF000B40", "pointer", "0xFFF000B38"],
          pg: ["C_DATA", "0xFFF000B48", "pointer", "0x600"],
        },
      }] as any,
    };
    const memory = normalizeMemory(pt);
    const a = memory.frames[0].cells.find((c) => c.name === "a")!;
    const p = memory.frames[0].cells.find((c) => c.name === "p")!;
    const pg = memory.frames[0].cells.find((c) => c.name === "pg")!;
    const g = memory.globals.find((c) => c.name === "g")!;

    expect(p).toMatchObject({ kind: "reference", unresolved: false, targetAddress: "0xFFF000B38" });
    expect(p.targetId).toBe(a.id);
    expect(pg.targetId).toBe(g.id);
    expect(memory.links.map((l) => [l.fromName, l.targetAddress])).toEqual([
      ["p", "0xFFF000B38"],
      ["pg", "0x600"],
    ]);
  });

  it("normalizes stack frames, globals, heap entries, resolved links, and unresolved references", () => {
    const memory = normalizeMemory(point);

    expect(memory.globals.map((cell) => cell.name)).toEqual(["gp"]);
    expect(memory.frames[0].name).toBe("main");
    expect(memory.frames[0].cells.map((cell) => cell.name)).toEqual(["x", "p", "missing", "items"]);
    expect(memory.heap).toHaveLength(1);
    expect(memory.heap[0]).toMatchObject({
      source: "heap",
      name: "0x100",
      address: "0x100",
      displayValue: "7",
    });

    const p = memory.frames[0].cells.find((cell) => cell.name === "p");
    const missing = memory.frames[0].cells.find((cell) => cell.name === "missing");
    const gp = memory.globals.find((cell) => cell.name === "gp");

    expect(p?.targetId).toBe(memory.heap[0].id);
    expect(gp?.targetId).toBe(memory.heap[0].id);
    expect(missing).toMatchObject({ kind: "reference", unresolved: true, targetAddress: "0x999" });
    expect(memory.links.map((link) => [link.fromName, link.targetAddress])).toEqual([
      ["gp", "0x100"],
      ["p", "0x100"],
    ]);
  });
});

function gcell(p: Partial<NormalizedCell>): NormalizedCell {
  return { id: "id", name: "n", source: "stack", kind: "scalar", address: null, type: null, displayValue: "", rawValue: null, ...p };
}

function row(id: string, vals: string[]): NormalizedCell {
  return gcell({
    id, name: id, kind: "container", containerKind: "vector",
    children: vals.map((v, i) => gcell({ id: `${id}-${i}`, name: `[${i}]`, displayValue: v })),
  });
}

describe("compiler-internal stack locals", () => {
  it("flags top-level locals whose name starts with __ as internal", () => {
    const point = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {}, heap: {},
      stack_to_render: [{
        unique_hash: "f1", frame_id: "f1", func_name: "main",
        ordered_varnames: ["v", "__for_range"],
        encoded_locals: {
          v: ["C_DATA", "0x10", "int", 5],
          __for_range: ["C_DATA", "0x18", "int", 9],
        },
      }],
    } as unknown as ExecPoint;
    const cells = normalizeMemory(point).frames[0].cells;
    expect(cells.find((c) => c.name === "__for_range")!.internal).toBe(true);
    expect(cells.find((c) => c.name === "v")!.internal).toBeFalsy();
  });
});

describe("shadowed locals in ordered_varnames", () => {
  // Valgrind reports one entry per lexical block, so a name declared in both a
  // for-loop and the enclosing function body arrives twice. The tracer now
  // collapses that to the innermost declaration, but traces produced before
  // that fix (and any future block the DWARF walk double-reports) must not
  // render one cell per occurrence -- they'd all share a cell id, which is
  // also a React key collision.
  it("renders one cell per name even when a name repeats", () => {
    const point = {
      line: 12, event: "step_line", func_name: "f", stdout: "",
      ordered_globals: [], globals: {}, heap: {},
      stack_to_render: [{
        unique_hash: "f1", frame_id: "f1", func_name: "f",
        ordered_varnames: ["j", "i", "n", "i", "j"],
        encoded_locals: {
          i: ["C_DATA", "0x10", "int", 1],
          j: ["C_DATA", "0x14", "int", 1],
          n: ["C_DATA", "0x18", "int", 4],
        },
      }],
    } as unknown as ExecPoint;
    const cells = normalizeMemory(point).frames[0].cells;
    expect(cells.map((c) => c.name)).toEqual(["j", "i", "n"]);
    expect(new Set(cells.map((c) => c.id)).size).toBe(3);
  });
});

describe("empty vector decode", () => {
  it("renders an empty vector (_M_start = 0x0) as a container, not raw guts", () => {
    const point = {
      line: 1, event: "step_line", func_name: "main", stdout: "",
      ordered_globals: [], globals: {}, heap: {},
      stack_to_render: [{
        unique_hash: "f1", frame_id: "f1", func_name: "main",
        ordered_varnames: ["v"],
        encoded_locals: {
          v: ["C_STRUCT", "0x10", "std::vector<int, std::allocator<int> >",
            ["<anon_field>", ["C_STRUCT", "0x10", "_Vector_base<int, std::allocator<int> >",
              ["_M_impl", ["C_STRUCT", "0x10", "_Vector_impl",
                ["_M_start", ["C_DATA", "0x10", "pointer", "0x0"]],
                ["_M_finish", ["C_DATA", "0x18", "pointer", "0x0"]],
                ["_M_end_of_storage", ["C_DATA", "0x20", "pointer", "0x0"]]]]]]],
        },
      }],
    } as unknown as ExecPoint;
    const v = normalizeMemory(point).frames[0].cells.find((c) => c.name === "v")!;
    expect(v.kind).toBe("container");
    expect(v.containerKind).toBe("vector");
    expect(v.length).toBe(0);
    expect(v.displayValue).toBe("vector<int> · 0");
  });
});

describe("gridShape", () => {
  it("reports collection rank for nested indexed containers", () => {
    const inner = (id: string) => gcell({ id, kind: "container", children: [row(`${id}a`, ["1", "2"]), row(`${id}b`, ["3", "4"])] });
    const cube = gcell({ id: "cube", kind: "container", children: [inner("x"), inner("y")] });
    expect(collectionDepth(row("r0", ["1", "2", "3"]))).toBe(1);
    expect(collectionDepth(inner("matrix"))).toBe(2);
    expect(collectionDepth(cube)).toBe(3);
  });

  it("returns rows×cols for a rectangular 2D container", () => {
    const m = gcell({ id: "m", kind: "container", containerKind: "vector",
      children: [row("r0", ["1", "2", "3"]), row("r1", ["4", "5", "6"])] });
    expect(gridShape(m)).toEqual({ rows: 2, cols: 3 });
  });
  it("returns null for a jagged 2D container", () => {
    const m = gcell({ id: "m", kind: "container",
      children: [row("r0", ["1", "2"]), row("r1", ["3", "4", "5"])] });
    expect(gridShape(m)).toBeNull();
  });
  it("returns null for a 1D container (children have no children)", () => {
    expect(gridShape(row("r0", ["1", "2", "3"]))).toBeNull();
  });
  it("returns null for fewer than 2 rows", () => {
    const m = gcell({ id: "m", kind: "container", children: [row("r0", ["1", "2"])] });
    expect(gridShape(m)).toBeNull();
  });
  it("returns null when the cell is not array/container", () => {
    const s = gcell({ id: "s", kind: "struct", children: [row("r0", ["1"]), row("r1", ["2"])] });
    expect(gridShape(s)).toBeNull();
  });
  it("returns null for a 3D container so the renderer can show 2D slices", () => {
    const inner = (id: string) => gcell({ id, kind: "container", children: [row(`${id}a`, ["1", "2"]), row(`${id}b`, ["3", "4"])] });
    const m = gcell({ id: "m", kind: "container", children: [inner("x"), inner("y")] });
    expect(gridShape(m)).toBeNull();
  });
});

describe("typed scalar formatting", () => {
  const decode = (type: string, value: unknown) =>
    decodeMemoryValue(["C_DATA", "0x10", type, value], "x", "stack", "f1");

  it("renders bool 0/1 as false/true", () => {
    expect(decode("bool", 0).displayValue).toBe("false");
    expect(decode("bool", 1).displayValue).toBe("true");
  });
  it("keeps <UNINITIALIZED> bool as-is", () => {
    expect(decode("bool", "<UNINITIALIZED>").displayValue).toBe("<UNINITIALIZED>");
  });
  it("renders printable char codes as quoted characters", () => {
    expect(decode("char", 65).displayValue).toBe("'A'");
    expect(decode("char", 32).displayValue).toBe("' '");
  });
  it("renders common control chars as escapes", () => {
    expect(decode("char", 0).displayValue).toBe("'\\0'");
    expect(decode("char", 10).displayValue).toBe("'\\n'");
    expect(decode("char", 9).displayValue).toBe("'\\t'");
  });
  it("leaves non-printable char codes numeric", () => {
    expect(decode("char", 200).displayValue).toBe("200");
  });
  it("does not quote unsigned char (byte-valued) scalars", () => {
    expect(decode("unsigned char", 65).displayValue).toBe("65");
  });
  it("keeps big integers received as quoted strings intact", () => {
    expect(decode("long long unsigned int", "18446744073709551615").displayValue)
      .toBe("18446744073709551615");
  });
});

const leaf = (id: string): NormalizedCell => ({
  id, name: id, source: "stack", kind: "scalar",
  address: null, type: "int", displayValue: "0", rawValue: 0,
});
function parent(id: string, kids: NormalizedCell[]): NormalizedCell {
  return { ...leaf(id), kind: "container", children: kids };
}

describe("findCellById", () => {
  it("finds a top-level cell", () => {
    const cells = [leaf("a"), leaf("b")];
    expect(findCellById(cells, "b")?.id).toBe("b");
  });
  it("finds a nested child", () => {
    const cells = [parent("pq", [leaf("pq-0"), leaf("pq-1")])];
    expect(findCellById(cells, "pq-1")?.id).toBe("pq-1");
  });
  it("finds a deeply nested child", () => {
    const cells = [parent("outer", [parent("mid", [leaf("deep")])])];
    expect(findCellById(cells, "deep")?.id).toBe("deep");
  });
  it("returns null when absent", () => {
    expect(findCellById([leaf("a")], "missing")).toBeNull();
  });
});

it("returns empty memory for a compile-error-shaped point with no state", () => {
  const point = {
    line: 10,
    event: "uncaught_exception",
    exception_msg: "error: 'INT_MAX' was not declared in this scope",
  } as unknown as ExecPoint;
  const mem = normalizeMemory(point);
  expect(mem.globals).toEqual([]);
  expect(mem.frames).toEqual([]);
  expect(mem.heap).toEqual([]);
  expect(mem.links).toEqual([]);
});

// GCC 13 emits `auto [a, b] = pair;` as a hidden "<anon_var>" local holding
// the pair plus one reference-like pointer per binding name.
describe("C++17 structured bindings", () => {
  const steps = (structuredBindings as any).trace as ExecPoint[];
  const step = lastLiveStep(steps, "s", 6); // before main's closing brace
  const memory = normalizeMemory(step);
  const cells = memory.frames[0].cells;
  const hidden = cells.find((c) => c.name === "[a, b]");

  it("names the hidden object after its bindings, in declaration order", () => {
    expect(hidden).toBeDefined();
    expect(cells.some((c) => c.name === "<anon_var>")).toBe(false);
  });

  it("renders each binding as a reference into the hidden object's members", () => {
    const first = findCellById(hidden ? [hidden] : [], memory.links.find((l) => l.fromName === "a")?.toId ?? "");
    const second = findCellById(hidden ? [hidden] : [], memory.links.find((l) => l.fromName === "b")?.toId ?? "");
    expect(cells.find((c) => c.name === "a")?.kind).toBe("reference");
    expect(cells.find((c) => c.name === "b")?.kind).toBe("reference");
    expect(first?.name).toBe("first");
    expect(first?.displayValue).toBe("4");
    expect(second?.name).toBe("second");
    expect(second?.displayValue).toBe("5");
  });
});
