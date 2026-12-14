#!/bin/bash
# Compatibility entry point for the original desktop preview.
set -euo pipefail
exec "$(dirname "$0")/../run.sh"
