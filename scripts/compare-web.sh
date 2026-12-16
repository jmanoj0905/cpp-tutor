#!/bin/bash
# Reproduce the last web release's models in a temporary checkout. The only
# change to its decoder is the compact representation for huge graph ranges.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
base=eb2aa6be5fbc5a36ecdcc912d26366664c103dde
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"
mkdir -p "$HOME/.cache/cpp-tutor"
export CPP_TUTOR_GATE_DIR
CPP_TUTOR_GATE_DIR=$(mktemp -d "$HOME/.cache/cpp-tutor/comparison.XXXXXXXX")
out=$CPP_TUTOR_GATE_DIR
echo "Reference data and reports in $out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git archive "$base" frontend | tar -x -C "$work"
(cd "$work" && git apply --no-index --unidiff-zero "$root/tests/reference/compact-graph.patch")
cp tests/reference/*.ts "$work/frontend/tests/"
# Fixtures that exist only in this repo are absent from the archived frontend,
# so its exporters would skip them and the gate would find no golden. Copy them
# in at the same relative path (the golden key is group__name); never overwrite
# a legacy fixture.
(cd tests/fixtures && find . -name '*.json' -print) | while IFS= read -r rel; do
  dest="$work/frontend/tests/fixtures/$rel"
  if [ ! -e "$dest" ]; then
    mkdir -p "$(dirname "$dest")"
    cp "tests/fixtures/$rel" "$dest"
  fi
done
docker image inspect cpp-tutor-recorder:dev cpp-tutor-tracer:dev >/dev/null
mkdir "$out/extras"
for file in tests/equivalence/*.cpp; do
  name=$(basename "$file" .cpp)
  echo "Web tracer — $name"
  docker run --rm --net=none --memory=4g --cpus=1 --pids-limit=128 cpp-tutor-tracer:dev \
    python /opt/tracer/run_cpp_backend.py "$(cat "$file")" cpp --jsondump \
    > "$out/extras/$name.json" 2>"$out/$name.log"
done
(
  cd "$work/frontend"
  npm ci --no-audit --no-fund
  EXPORT_VISUAL_DIR="$out/goldens" EXPORT_ANALYSES_DIR="$out/goldens/analyses" \
    EXTRAS_DIR="$out/extras" OVERRIDES_DIR="$root/tests/equivalence/overrides" \
    npx vitest run tests/exportVisual.test.ts tests/exportAnalyses.test.ts
)
cargo build --release --locked -p cpp-tutor-cli
cli="$CARGO_TARGET_DIR/release/cpp-tutor"
"$cli" gate
cp "$out/gate-report.md" "$out/steps-memory.md"
diff -u crates/cli/tests/data/gate-counts.txt "$out/gate-counts.txt"
CPP_TUTOR_GATE=1 cargo test --release --locked -p cpp-tutor-cli --test migration -- --ignored
# Always run the same-input replay, even if the independent comparison finds
# differences. Return the strict verdict unchanged.
status=0
"$cli" gate --analyses --dump || status=$?
cp "$out/gate-report.md" "$out/analyses.md"
(
  cd "$work/frontend"
  ANALYSIS_REPLAY_DIR="$out/engine" npx vitest run tests/analysisReplay.test.ts
)
echo "Reports in $out"
exit "$status"
