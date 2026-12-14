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
if docker info >/dev/null 2>&1; then
  image=cpp-tutor-recorder:dev
  if ! docker image inspect "$image" >/dev/null 2>&1; then
    docker build -t "$image" recorder/
  fi
else
  echo "Docker is unavailable. The editor works offline. Start Docker and rerun ./run.sh to enable recording." >&2
fi
exec scripts/bundle-app.sh
