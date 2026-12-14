#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
./install.sh
exec open "$HOME/.cache/cpp-tutor/dist/cpp-tutor.app"
