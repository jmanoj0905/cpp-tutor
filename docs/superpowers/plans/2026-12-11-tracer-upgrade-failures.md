# Tracer upgrade: frontend failures after fixture regeneration

Work queue for Phase B of `2026-12-11-tracer-toolchain-upgrade.md`. Produced
by running every test file on its own (`npx vitest run <file>`, 90 s timeout)
against the fixtures regenerated with the GCC 13 / Valgrind 3.28 tracer. A
whole-suite `npm test` does not finish: two files run out of memory and one
hangs, which takes the run down with them.

## Task 9: `std::string` (SSO)

No existing test fails. The string tests still pass on the regenerated
fixtures; Task 9 adds the SSO coverage the plan specifies.

## Task 10: vector / deque / array / `vector<bool>` / iterator

- `tests/memoryModel.test.ts`: decodes std::vector with size from pointer arithmetic and inlined elements
- `tests/stl/deque.test.ts`: decodes elements front-to-back
- `tests/stl/iterator.test.ts`: links it and p to a v element cell
- `tests/stl/vector-bool.test.ts`: renders ? placeholders when the tracer omits the word values
- `tests/stl/vector-vector-bool.test.ts`: decodes each inner vector<bool> to concrete true/false values
  (and, in the whole-suite run, the worker runs out of memory: the
  `vector<bool>` size comes from two `_M_p` pointers with no upper bound, and
  GCC 13 leaves defined but stale stack bytes in them before construction)
- `tests/graph/fixtures.smoke.test.ts`: HANG (90 s timeout)

## Task 11: `list` / `forward_list`

- `tests/stl/node-containers.test.ts`: recovers real values for a populated std::list by walking its node chain
- `tests/stl/nodeChain.test.ts`: worker runs out of memory

## Task 12: map / set / unordered

- `tests/stl/node-containers.test.ts`: recovers std::map as sorted key/value rows; recovers std::set as sorted values; recovers std::multimap and std::multiset duplicates; recovers std::unordered_map as key/value rows; recovers unordered set-like duplicates; recovers std::unordered_multimap duplicate-key rows
- `tests/dpKeyedWrites.test.ts`: tracks the memo map by key, not by positional cell id; reports each key written exactly once despite rehashing; takes its self-reference from the memo guard, not from the write statement
- `tests/dpProvenance.test.ts`: renders the key, not the grid coord, and reads the value by key
- `tests/dpRealWorld.test.ts`: map-memo detects the unordered_map memo as a top-down table
- `tests/MemoryView.dp.test.tsx`: solve's own per-invocation memo alias has an unstable id, but is never a key in the tracked-table map

## Task 13: pair / tuple / bitset / smart pointers / adaptors

- `tests/stl/structLike.test.ts`: tuple falls back to struct when trace is incomplete (old tracer omits elements 1+); decodes unique_ptr as a reference to its pointee (real fixture)

## Task 14: step indices, step counts, call-tree shape

- `tests/callTree.fixtures.test.ts`: nqueens: ok() and place() labels never leak a later-scoped local or a post-return glitch value; mutual: isEven/isOdd alternate down the chain; a parent's label never absorbs a popped callee's leftover locals
- `tests/dpModel.test.ts`: at the a=8, k=2 write: reads resolve to dp[8 - coins[2]] = dp[4]; at the a=3, k=1 write: reads resolve to dp[3 - coins[1]] = dp[0]

## Pre-existing, not caused by the upgrade

- `tests/CodePanel.test.tsx`: replaces the whole document, fires onChange, and is undoable in one step (fails identically on `main` at 17ff855)
