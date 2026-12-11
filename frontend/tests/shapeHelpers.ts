import type { NormalizedCell } from "../src/viz/memoryModel";

/** Hand-built heap struct cell in the exact shape normalizeMemory emits. */
export function structCell(
  addr: string,
  type: string,
  members: Array<Partial<NormalizedCell> & { name: string }>,
): NormalizedCell {
  const id = `heap-heap-${addr}`;
  return {
    id, name: addr, source: "heap", kind: "struct", address: addr, type,
    displayValue: type, rawValue: null,
    children: members.map((m) => ({
      id: `${id}-${m.name}`, name: m.name, source: "heap", kind: m.kind ?? "scalar",
      address: null, type: m.type ?? "int", displayValue: m.displayValue ?? "0",
      rawValue: null, ...(m.targetAddress ? { targetAddress: m.targetAddress } : {}),
    })),
  };
}

export const listNode = (addr: string, val: number, next: string | null): NormalizedCell =>
  structCell(addr, "ListNode", [
    { name: "val", type: "int", displayValue: String(val) },
    next
      ? { name: "next", type: "ListNode *", kind: "reference", displayValue: `-> ${next}`, targetAddress: next }
      : { name: "next", type: "ListNode *", displayValue: "0x0" },
  ]);

export const treeNode = (addr: string, val: number, left: string | null, right: string | null): NormalizedCell =>
  structCell(addr, "TreeNode", [
    { name: "val", type: "int", displayValue: String(val) },
    left
      ? { name: "left", type: "TreeNode *", kind: "reference", displayValue: `-> ${left}`, targetAddress: left }
      : { name: "left", type: "TreeNode *", displayValue: "0x0" },
    right
      ? { name: "right", type: "TreeNode *", kind: "reference", displayValue: `-> ${right}`, targetAddress: right }
      : { name: "right", type: "TreeNode *", displayValue: "0x0" },
  ]);

/** Trie node: a `children[count]` array of self-pointers + an endOfWord bool.
 *  `edges` maps array index -> target address for the non-null slots. */
export const trieNode = (
  addr: string,
  edges: Record<number, string>,
  endOfWord = false,
  count = 26,
  ownType = "TrieNode",
): NormalizedCell => {
  const id = `heap-heap-${addr}`;
  const elements: NormalizedCell[] = Array.from({ length: count }, (_, i) => {
    const target = edges[i];
    return {
      id: `${id}-children-${i}`, name: `[${i}]`, source: "heap",
      kind: target ? "reference" : "scalar", address: null, type: "TrieNode *",
      displayValue: target ? `-> ${target}` : "0x0", rawValue: null,
      ...(target ? { targetAddress: target } : {}),
    };
  });
  return {
    id, name: addr, source: "heap", kind: "struct", address: addr, type: ownType,
    displayValue: ownType, rawValue: null,
    children: [
      { id: `${id}-children`, name: "children", source: "heap", kind: "array",
        address: null, type: `${ownType} *[${count}]`, displayValue: "array",
        rawValue: null, children: elements },
      { id: `${id}-endOfWord`, name: "endOfWord", source: "heap", kind: "scalar",
        address: null, type: "bool", displayValue: endOfWord ? "true" : "false", rawValue: null },
    ],
  };
};

/** Index of the first step matching `pred`, or -1. Tests locate "the step
 *  where X" with a predicate instead of a hard-coded index, so a tracer that
 *  adds or drops a step (GCC 13 steps on main's closing brace) doesn't
 *  silently move them. */
export function stepWhere<P>(trace: readonly P[], pred: (p: P, i: number) => boolean): number {
  return trace.findIndex(pred);
}

/** Index of the last step matching `pred`, or -1. */
export function lastStepWhere<P>(trace: readonly P[], pred: (p: P, i: number) => boolean): number {
  for (let i = trace.length - 1; i >= 0; i--) if (pred(trace[i], i)) return i;
  return -1;
}

/** The last step that still has local `name` in its top frame and runs a line
 *  before the frame function's closing brace — i.e. before the destructors
 *  have freed the container's buffers. `closingLine` is that brace's line. */
export function lastLiveStep<P extends { line: number; stack_to_render?: unknown }>(
  trace: readonly P[], name: string, closingLine: number,
): P {
  const i = lastStepWhere(trace, (p) =>
    p.line < closingLine && !!(p.stack_to_render as any)?.[0]?.encoded_locals?.[name]);
  if (i < 0) throw new Error(`no live step has local ${name}`);
  return trace[i];
}
