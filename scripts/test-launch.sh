#!/bin/bash
# Exercise the normal launch path without requiring a window or Docker daemon.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp" PATH="$tmp:$PATH"
for tool in open docker cargo plutil codesign; do
  cat > "$tmp/$tool" <<'STUB'
#!/bin/bash
set -eu
echo "${0##*/} $*" >> "$HOME/log"
case "${0##*/} $1" in
  'docker info')
    if [[ ${STALL:-0} = 1 ]]; then exec sleep 12; fi
    test "${OFFLINE:-0}" = 0 ;;
  'docker image') test -e "$HOME/image" ;;
  'docker build') touch "$HOME/image" ;;
  'cargo build')
    mkdir -p "$CARGO_TARGET_DIR/release"
    touch "$CARGO_TARGET_DIR/release/cpp-tutor-app" ;;
  'open '*) test -x "$1/Contents/MacOS/cpp-tutor-app" ;;
esac
STUB
  chmod +x "$tmp/$tool"
done
unset CARGO_TARGET_DIR
./run.sh
./run.sh
test "$(grep -c '^docker build .*cpp-tutor-recorder:dev' "$tmp/log")" = 1
test "$(grep -c '^open .*cpp-tutor.app$' "$tmp/log")" = 2
test "$(grep -c '^cargo build .*--locked .*cpp-tutor-app' "$tmp/log")" = 2
OFFLINE=1 ./run.sh
test "$(grep -c '^open .*cpp-tutor.app$' "$tmp/log")" = 3
SECONDS=0
STALL=1 ./run.sh
test "$SECONDS" -lt 11
test "$(grep -c '^open .*cpp-tutor.app$' "$tmp/log")" = 4
echo "First, repeat, offline and stalled-Docker launch checks passed."
