#!/usr/bin/env bash
# Trace every fixture program with a given tracer image, for comparison
# against the committed fixtures with scripts/compare_traces.py.
# Usage: scripts/tracer-corpus.sh <tracer-image> <out-dir>
# Writes <out-dir>/<group>__<name>.json and .err per fixture; the last line
# printed is "corpus-seconds <n>".
set -euo pipefail
image="$1"; out="$2"
root="$(cd "$(dirname "$0")/.." && pwd)"
fixtures="$root/frontend/tests/fixtures"
mkdir -p "$out"
start=$(date +%s)
while IFS= read -r f; do
  rel="${f#"$fixtures"/}"; key="${rel%.json}"; key="${key//\//__}"
  code="$(python3 -c 'import json,sys
d=json.load(open(sys.argv[1]))
if isinstance(d,dict) and "code" in d and "trace" in d: sys.stdout.write(d["code"])
else: sys.exit(3)' "$f")" || continue
  t0=$(date +%s)
  # Same argv as backend/app/tracer_service._TRACER_ARGV.
  timeout 200 docker run --rm --net=none "$image" \
    python /opt/tracer/run_cpp_backend.py "$code" cpp --jsondump \
    > "$out/$key.json" 2> "$out/$key.err" || echo "  (exit $?)" >> "$out/$key.err"
  echo "$key $(( $(date +%s) - t0 ))s"
done < <(find "$fixtures" -name '*.json' | sort)
echo "corpus-seconds $(( $(date +%s) - start ))"
