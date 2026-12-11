#!/usr/bin/env bash
# Re-record the engine's DWARF/load-bias test data with the recorder image
# (`cpp-tutor-recorder:dev`). Run from anywhere; needs Docker.
#
# For each program this copies the recorder's `usercode.exe` and `run.tlog`
# to `<name>.exe` and `<name>.tlog` next to this script.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../../.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"

record() { # <name> <source>
  local dir
  dir="$(cd "$root" && cargo run -q -p cpp-tutor-cli -- record "$2")"
  cp "$dir/usercode.exe" "$here/$1.exe"
  cp "$dir/run.tlog" "$here/$1.tlog"
}

for name in loops_returns heap_interior statics_globals ptr_literals; do
  record "$name" "tracer/equivalence/$name.cpp"
done
record dwarf_types "crates/engine/tests/data/dwarf_types.cpp"
ls -l "$here"
