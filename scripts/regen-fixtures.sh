#!/usr/bin/env bash
# Regenerate the frontend test fixtures from the real tracer. Fixtures are
# never hand-edited; rerun this after any tracer change instead.
#
# Usage: scripts/regen-fixtures.sh [group]
#   group: cpp17 | dp | graph | recursion | shapes | stl | ub | root
#   (no group: all of them)
#
# Requires the backend on :8000 (cd backend && .venv/bin/uvicorn app.api:app
# --port 8000) backed by a freshly built tracer image, and that image tagged
# cpp-tutor-tracer:dev for the one raw-tracer fixture.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
fixtures="$root/frontend/tests/fixtures"
want="${1:-all}"

for group in cpp17 dp graph recursion shapes stl ub; do
  if [ "$want" = all ] || [ "$want" = "$group" ]; then
    echo "== $group"
    "$fixtures/$group/generate.sh"
  fi
done

if [ "$want" = all ] || [ "$want" = root ]; then
  echo "== root"
  for name in trie vector-trace; do
    python3 - "$fixtures/$name" <<'EOF'
import json, sys, urllib.request
base = sys.argv[1]
code = open(base + ".cpp").read()
req = urllib.request.Request(
    "http://localhost:8000/api/trace",
    data=json.dumps({"code": code, "lang": "cpp"}).encode(),
    headers={"Content-Type": "application/json"},
)
body = urllib.request.urlopen(req, timeout=240).read().decode()
parsed = json.loads(body)
assert "trace" in parsed, f"{base}: unexpected response {list(parsed)[:5]}"
open(base + ".json", "w").write(body)
print(f"  {base}.json: {len(parsed['trace'])} steps")
EOF
  done
fi

if [ "$want" = all ] || [ "$want" = dp ]; then
  # Raw tracer output (not an API response): the compile-error shape the
  # backend converts into {status: "compile_error"}.
  echo "== dp/compile-error-trace (raw tracer)"
  docker run --rm --net=none cpp-tutor-tracer:dev python /opt/tracer/run_cpp_backend.py \
    "$(cat "$fixtures/dp/compile-error-trace.cpp")" cpp --jsondump \
    > "$fixtures/dp/compile-error-trace.json"
  python3 -c 'import json,sys; t=json.load(open(sys.argv[1]))["trace"]; assert len(t)==1 and t[0]["event"]=="uncaught_exception", t; print("  ok:", t[0]["exception_msg"][:60])' \
    "$fixtures/dp/compile-error-trace.json"
fi
