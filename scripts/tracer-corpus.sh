#!/usr/bin/env bash
# Trace every fixture program with a given tracer image, for comparison
# against the committed fixtures with scripts/compare_traces.py.
# Usage: scripts/tracer-corpus.sh <tracer-image> <out-dir> [fixtures-dir]
# fixtures-dir defaults to frontend/tests/fixtures. Writes
# <out-dir>/<group>__<name>.json and .err per fixture and prints
# "<key> <seconds>s" per fixture; the last line is "corpus-seconds <n>".
# Each container gets one CPU so timings are comparable run to run.
set -euo pipefail
image="$1"; out="$2"
root="$(cd "$(dirname "$0")/.." && pwd)"
fixtures="${3:-$root/frontend/tests/fixtures}"
fixtures="${fixtures%/}"
mkdir -p "$out"
now() { python3 -c 'import time;print(time.time())'; }
secs() { python3 -c 'import sys;print(f"{float(sys.argv[2])-float(sys.argv[1]):.1f}")' "$1" "$2"; }
start=$(now)
while IFS= read -r f; do
  rel="${f#"$fixtures"/}"; key="${rel%.json}"; key="${key//\//__}"
  code="$(python3 -c 'import json,sys
d=json.load(open(sys.argv[1]))
if isinstance(d,dict) and "code" in d and "trace" in d: sys.stdout.write(d["code"])
else: sys.exit(3)' "$f")" || continue
  t0=$(now)
  # Same argv as backend/app/tracer_service._TRACER_ARGV.
  timeout 200 docker run --rm --net=none --cpus=1 --memory=4g "$image" \
    python /opt/tracer/run_cpp_backend.py "$code" cpp --jsondump \
    > "$out/$key.json" 2> "$out/$key.err" || echo "  (exit $?)" >> "$out/$key.err"
  echo "$key $(secs "$t0" "$(now)")s"
done < <(find "$fixtures" -name '*.json' | sort)
echo "corpus-seconds $(secs "$start" "$(now)")"
