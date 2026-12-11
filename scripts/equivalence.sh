#!/usr/bin/env bash
# Exact baseline-vs-candidate tracer equivalence over every fixture program
# plus tracer/equivalence/*.cpp.
# Usage: scripts/equivalence.sh <baseline-image> <candidate-image> <out-dir>
# The baseline is traced twice; paths where its two runs differ (stack
# garbage holding per-run random words) are noise and not compared. Each
# baseline run is reused when its .done marker exists. Prints the
# compare_traces.py --exact rows, its OK/DIFF/FAIL counter, then a
# "key baseline_s candidate_s" timing table. Exits with compare's status.
set -euo pipefail
base_img="$1"; cand_img="$2"; out="$3"
root="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$out"

rm -rf "$out/fixtures"
cp -R "$root/frontend/tests/fixtures" "$out/fixtures"
mkdir -p "$out/fixtures/extras"
for src in "$root"/tracer/equivalence/*.cpp; do
  name="$(basename "$src" .cpp)"
  python3 -c 'import json,sys
json.dump({"code": open(sys.argv[1]).read(), "trace": []}, open(sys.argv[2], "w"))' \
    "$src" "$out/fixtures/extras/$name.json"
done

for run in baseline baseline2; do
  if [[ ! -f "$out/$run/.done" ]]; then
    echo "== $run: $base_img"
    "$root/scripts/tracer-corpus.sh" "$base_img" "$out/$run" "$out/fixtures" \
      | tee "$out/$run.txt"
    touch "$out/$run/.done"
  fi
done
echo "== candidate: $cand_img"
"$root/scripts/tracer-corpus.sh" "$cand_img" "$out/candidate" "$out/fixtures" \
  | tee "$out/candidate.txt"

status=0
python3 "$root/scripts/compare_traces.py" "$out/baseline" "$out/candidate" \
  --exact --noise "$out/baseline2" \
  | tee "$out/compare.txt" || status=$?

echo "key baseline_s candidate_s"
python3 - "$out/baseline.txt" "$out/candidate.txt" <<'PY'
import sys
def load(p):
    rows = {}
    for line in open(p):
        k, _, t = line.strip().rpartition(" ")
        if k and t.endswith("s"):
            rows[k] = t
    return rows
b, c = load(sys.argv[1]), load(sys.argv[2])
for k in b:
    print(k, b[k], c.get(k, "-"))
PY
exit "$status"
