#!/usr/bin/env bash
# Re-record the engine's DWARF/load-bias test data with the recorder image
# (`cpp-tutor-recorder:dev`). Run from anywhere; needs Docker.
#
# For each program this gzips the recorder's `usercode.exe` and `run.tlog`
# to `<name>.exe.gz` and `<name>.tlog.gz` next to this script (the tests
# decompress them; raw binaries stay out of the repo).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../../.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"

record() { # <name> <source>
  local dir
  dir="$(cd "$root" && cargo run -q -p cpp-tutor-cli -- record "$2")"
  gzip -9 -n -c "$dir/usercode.exe" > "$here/$1.exe.gz"
  gzip -9 -n -c "$dir/run.tlog" > "$here/$1.tlog.gz"
}

for name in loops_returns heap_interior statics_globals ptr_literals long_run; do
  record "$name" "tests/equivalence/$name.cpp"
done
record dwarf_types "crates/engine/tests/data/dwarf_types.cpp"
record fib "tests/fixtures/recursion/fib.cpp"
record decode_core "crates/engine/tests/data/decode_core.cpp"
record stl_contiguous "crates/engine/tests/data/stl_contiguous.cpp"
record stl_allocs "crates/engine/tests/data/stl_allocs.cpp"
record stl_nodes "crates/engine/tests/data/stl_nodes.cpp"
record pointerlike "crates/engine/tests/data/pointerlike.cpp"
record calls "crates/engine/tests/data/calls.cpp"
record escapes "crates/engine/tests/data/escapes.cpp"
record moves "crates/engine/tests/data/moves.cpp"
record nested "crates/engine/tests/data/nested.cpp"
record returned "crates/engine/tests/data/returned.cpp"
record lists "crates/engine/tests/data/lists.cpp"
record indices "crates/engine/tests/data/indices.cpp"
record subject_heap "crates/engine/tests/data/subject_heap.cpp"
record subject_objects "crates/engine/tests/data/subject_objects.cpp"
record subject_topo "crates/engine/tests/data/subject_topo.cpp"
record subject_grid "crates/engine/tests/data/subject_grid.cpp"
record readable "crates/engine/tests/data/readable.cpp"
record arguments "crates/engine/tests/data/arguments.cpp"
# amd64.exe.gz and amd64.tlog.gz are from an amd64 computer: run this there with
# `record amd64 crates/engine/tests/data/amd64.cpp` alone.
# Budget benches (benches/decode.rs).
record bench_10k "crates/engine/tests/data/bench_10k.cpp"
record shortestPathDAG "tests/fixtures/graph/shortestPathDAG.cpp"
ls -l "$here"
