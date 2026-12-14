#!/bin/bash
# Prepare the macOS app. Docker can be started later to enable Visualize.
set -euo pipefail
cd "$(dirname "$0")"
if [[ $(uname -s) != Darwin || $(uname -m) != arm64 ]]; then
  echo "The desktop app requires an Apple Silicon Mac." >&2
  exit 1
fi
if ! command -v cargo >/dev/null || ! xcode-select -p >/dev/null 2>&1; then
  echo "Install stable Rust and the Xcode command line tools first. See README.md." >&2
  exit 1
fi
# A running Docker client can still be waiting on a stopped VM. Bound
# discovery only. Building Valgrind may take several minutes.
probe_docker() {
  docker "$@" </dev/null >/dev/null 2>&1 &
  local pid=$!
  local deadline=$((SECONDS + 6))
  while kill -0 "$pid" 2>/dev/null; do
    if (( SECONDS >= deadline )); then
      kill -KILL "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
      return 124
    fi
    sleep 0.1
  done
  wait "$pid"
}
if probe_docker info; then
  image=cpp-tutor-recorder:dev
  if probe_docker image inspect "$image"; then
    :
  elif [[ $? == 124 ]]; then
    echo "Docker image check timed out. Opening the editor offline." >&2
  else
    docker build -t "$image" recorder/
  fi
else
  echo "Docker is unavailable. The editor works offline. Start Docker and rerun ./run.sh to enable recording." >&2
fi
exec scripts/bundle-app.sh
