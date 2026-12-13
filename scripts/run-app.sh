#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if docker info >/dev/null 2>&1 && ! docker image inspect cpp-tutor-recorder:dev >/dev/null 2>&1; then
  docker build -t cpp-tutor-recorder:dev recorder/
fi
scripts/bundle-app.sh
open "$HOME/.cache/cpp-tutor/dist/cpp-tutor.app"
