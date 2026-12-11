#!/usr/bin/env bash
# smoke-container.sh [IMAGE] — end-to-end check of the all-in-one image.
# Without IMAGE: builds tracer + app images locally first (cpp-tutor:local).
# With IMAGE: tests the given prebuilt image (used by CI after its own build).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

IMAGE="${1:-}"
if [ -z "$IMAGE" ]; then
  IMAGE="cpp-tutor:local"
  docker build -t cpp-tutor-tracer:dev tracer/
  docker build -t "$IMAGE" .
fi

PORT="${SMOKE_PORT:-18000}"
WORK="$(mktemp -d)"
CID="$(docker run -d --rm -p "$PORT:8000" "$IMAGE")"
cleanup() { docker stop "$CID" >/dev/null 2>&1 || true; rm -rf "$WORK"; }
trap cleanup EXIT

echo "==> waiting for server"
for _ in $(seq 1 30); do
  curl -fs "http://localhost:$PORT/" >/dev/null 2>&1 && break
  sleep 1
done
curl -fs "http://localhost:$PORT/" >/dev/null 2>&1 \
  || { echo "FAIL: server did not start within 30s" >&2; exit 1; }

echo "==> GET / serves the frontend"
curl -fs "http://localhost:$PORT/" | grep -q 'id="root"'

echo "==> POST /api/trace traces tracer/sample.cpp"
jq -Rs '{code: ., lang: "cpp"}' < tracer/sample.cpp > "$WORK/req.json"
curl -fs --max-time 90 -X POST "http://localhost:$PORT/api/trace" \
  -H 'Content-Type: application/json' --data "@$WORK/req.json" > "$WORK/resp.json"
jq -e '.trace | length > 0' "$WORK/resp.json" >/dev/null

echo "==> a heap-using program traces to completion, fast"
# Guards the driver deadlock that hit hosted (amd64): Valgrind output beyond a
# pipe buffer stalled every heap-using trace until the 180 s watchdog, which
# then returned it truncated. sample.cpp alone never touched the heap.
jq -n '{code: "#include <map>\nint main() {\n  std::map<int,int> m;\n  m[1] = 10;\n  m[2] = 20;\n  return (int)m.size();\n}\n", lang: "cpp"}' > "$WORK/map.json"
curl -fs --max-time 60 -X POST "http://localhost:$PORT/api/trace" \
  -H 'Content-Type: application/json' --data "@$WORK/map.json" > "$WORK/map-resp.json"
jq -e '.trace[-1].event == "return"' "$WORK/map-resp.json" >/dev/null \
  || { echo "FAIL: map program trace incomplete: $(jq -c '.trace[-1].event' "$WORK/map-resp.json")" >&2; exit 1; }

echo "==> compile error comes back structured"
jq -n '{code: "int main(){ return", lang: "cpp"}' > "$WORK/bad.json"
curl -fs -X POST "http://localhost:$PORT/api/trace" \
  -H 'Content-Type: application/json' --data "@$WORK/bad.json" > "$WORK/bad-resp.json"
jq -e '.status == "compile_error"' "$WORK/bad-resp.json" >/dev/null

echo "==> built frontend has no hardcoded API base"
rc=0
docker run --rm --entrypoint grep "$IMAGE" -rq "localhost:8000" /opt/cpp-tutor/static || rc=$?
if [ "$rc" -eq 0 ]; then
  echo "FAIL: dist contains localhost:8000 (VITE_API not applied)" >&2
  exit 1
elif [ "$rc" -ne 1 ]; then
  echo "FAIL: could not inspect /opt/cpp-tutor/static (grep exit $rc)" >&2
  exit 1
fi

echo "smoke OK: $IMAGE"
