#!/bin/bash
# Check that the app still draws every UI case as in its reference scenes,
# tests/ui-parity/reference/<case>.json.
#
#   scripts/ui-parity.sh [--only <prefix,...>] [--accept]
#
# Rebuilds the app bundle (scripts/bundle-app.sh), dumps every case in
# tests/ui-parity/cases.json with --dump-scene, then runs `cpp-tutor ui-diff`.
# --only is passed to ui-diff. --accept makes what the app draws now the new
# reference: look at the screenshots first, and commit it with the change
# that caused it. Needs Docker for the recordings.
#
# Output in $HOME/.cache/cpp-tutor/ui-parity/:
#   desktop/<case>.{png,json}   report.html
# Exits with ui-diff's status: 1 while anything differs (a case whose dump
# could not reach its state does). Exits 2 at once when a dump fails any
# other way (a panic, a recording error).
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"
cache="$HOME/.cache/cpp-tutor/ui-parity"

reference=tests/ui-parity/reference
only=()
accept=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --only)
      [[ $# -ge 2 ]] || { echo "--only needs a value" >&2; exit 2; }
      only=(--only "$2"); shift 2 ;;
    --accept) accept=1; shift ;;
    *) echo "usage: $0 [--only <prefix,...>] [--accept]" >&2; exit 2 ;;
  esac
done

scripts/bundle-app.sh
cargo build --release --locked -p cpp-tutor-cli
app="$HOME/.cache/cpp-tutor/dist/cpp-tutor.app/Contents/MacOS/cpp-tutor-app"

rm -rf "$cache/desktop"
mkdir -p "$cache/desktop"
cases=$(python3 -c 'import json, sys; print("\n".join(c["id"] for c in json.load(open(sys.argv[1]))))' \
  tests/ui-parity/cases.json)
# A dump may fail because the desktop cannot reach the case's state yet (a
# click or drag on an id it does not draw: "no node ... to click/drag").
# That case is listed as failed here and reported by ui-diff as present only
# in the reference, a difference, so the run still exits 1. Any
# other failure is a real error: print its output and stop.
failed=()
for id in $cases; do
  status=0
  out=$("$app" --dump-scene "$id" --out "$cache/desktop" 2>&1) || status=$?
  grep -E '^(DUMP|ERROR)' <<<"$out" || true
  if [[ $status -ne 0 || ! -f $cache/desktop/$id.json ]]; then
    # The app exits 1 for an unreachable state; a panic exits 101.
    if [[ $status -eq 1 ]] && grep -qE '^ERROR no node .+ to (click|drag)$' <<<"$out"; then
      failed+=("$id")
    else
      echo "$out" >&2
      echo "DUMP FAILED for $id (exit $status): not an unreachable state" >&2
      exit 2
    fi
  fi
done
if [[ ${#failed[@]} -gt 0 ]]; then
  echo "DUMP FAILED for ${#failed[@]} case(s): ${failed[*]}" >&2
fi

if [[ $accept == 1 ]]; then
  [[ ${#failed[@]} -eq 0 ]] || exit 1
  rm -rf "$reference"
  mkdir -p "$reference"
  # One node a line, so a change reads well in a diff.
  python3 - "$cache/desktop" "$reference" <<'PY'
import json, pathlib, sys
source, target = map(pathlib.Path, sys.argv[1:])
for path in sorted(source.glob("*.json")):
    scene = json.loads(path.read_text())
    nodes = scene.pop("nodes")
    lines = ",\n".join(
        json.dumps(n, separators=(",", ":"), ensure_ascii=False) for n in nodes)
    head = json.dumps(scene)[:-1]
    (target / path.name).write_text(f'{head}, "nodes": [\n{lines}\n]}}\n')
PY
  echo "accepted $(find "$reference" -name '*.json' | wc -l | tr -d ' ') cases"
  exit 0
fi

status=0
"$CARGO_TARGET_DIR/release/cpp-tutor" ui-diff "$reference" "$cache/desktop" \
  ${only[@]+"${only[@]}"} --report "$cache/report.html" || status=$?
echo "report: $cache/report.html"
exit "$status"
