#!/bin/bash
# Compare the desktop app with the web reference for every UI parity case.
#
#   scripts/ui-parity.sh [--only <prefix,...>]
#
# Captures the web reference first if it is missing (scripts/ui-reference.sh),
# rebuilds the app bundle (scripts/bundle-app.sh), dumps every case in
# tests/ui-parity/cases.json with --dump-scene, then runs `cpp-tutor ui-diff`.
# --only is passed to ui-diff. Needs Docker for the recordings.
#
# Output in $HOME/.cache/cpp-tutor/ui-parity/:
#   desktop/<case>.{png,json}   report.html (+ heat/)
# Exits with ui-diff's status: 1 while any difference is unclassified (a case
# whose dump could not reach its state is one). Exits 2 at once when a dump
# fails any other way (a panic, a recording error).
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"
cache="$HOME/.cache/cpp-tutor/ui-parity"

only=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --only)
      [[ $# -ge 2 ]] || { echo "--only needs a value" >&2; exit 2; }
      only=(--only "$2"); shift 2 ;;
    *) echo "usage: $0 [--only <prefix,...>]" >&2; exit 2 ;;
  esac
done

if ! compgen -G "$cache/web/*.json" > /dev/null; then
  scripts/ui-reference.sh
fi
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
# on the web side, an unclassified difference, so the run still exits 1. Any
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

status=0
"$CARGO_TARGET_DIR/release/cpp-tutor" ui-diff "$cache/web" "$cache/desktop" \
  ${only[@]+"${only[@]}"} --report "$cache/report.html" || status=$?
echo "report: $cache/report.html"
exit "$status"
