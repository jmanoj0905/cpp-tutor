#!/bin/bash
# Exercise release.sh against a local origin. No network, build or upload.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/release.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home" PATH="$tmp/bin:$PATH" LOG="$tmp/log"
export GIT_CONFIG_NOSYSTEM=1 GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
DIGEST="sha256:$(printf 'a%.0s' {1..64})"
export DIGEST
mkdir -p "$HOME" "$tmp/bin" "$tmp/repo"/{scripts,crates/app,.github}
touch "$LOG"

cat > "$tmp/bin/cargo" <<'STUB'
#!/bin/bash
echo "cargo $*" >> "$LOG"
if [[ $1 = test && ${TESTS_FAIL:-0} = 1 ]]; then exit 1; fi
STUB
cat > "$tmp/bin/gh" <<'STUB'
#!/bin/bash
echo "gh $*" >> "$LOG"
case "$1 $2" in
  'release view') test "${RELEASED:-0}" = 1 ;;
  'run list') echo 42 ;;
  'run watch') test "${RECORDER_FAILS:-0}" = 0 ;;
  'run download')
    while [[ $1 != --dir ]]; do shift; done
    echo "$DIGEST" > "$2/digest" ;;
esac
STUB
chmod +x "$tmp/bin"/*

cd "$tmp/repo"
cp "$script" scripts/
printf 'name = "cpp-tutor-app"\nversion = "1.2.3"\n' > crates/app/Cargo.toml
echo "## What's new in 1.2.3" > .github/release-notes.md
cat > scripts/package-dmg.sh <<'STUB'
#!/bin/bash
set -eu
dist="$HOME/.cache/cpp-tutor/dist"
mkdir -p "$dist/cpp-tutor.app/Contents/MacOS"
echo "${LEAK:-fine}" > "$dist/cpp-tutor.app/Contents/MacOS/cpp-tutor-app"
touch "$dist/cpp-tutor-1.2.3-arm64.dmg"{,.sha256}
echo "package $CPP_TUTOR_RECORDER_IMAGE at $(git rev-parse HEAD) in $PWD" >> "$LOG"
STUB
chmod +x scripts/*.sh
git init -q -b main
git add . && git commit -qm one
git init -q --bare "$tmp/origin.git"
git remote add origin "$tmp/origin.git"
git push -q origin main

fail() { echo "FAILED: $*" >&2; cat "$tmp/out" "$LOG" >&2; exit 1; }
tagged() { git ls-remote --exit-code origin refs/tags/v1.2.3 >/dev/null; }
uploaded() { grep -q '^gh release create' "$LOG"; }
# refuses <words in the message> [VAR=value]: stops, and uploads nothing.
refuses() {
  local why=$1; shift
  : > "$LOG"
  if env "$@" scripts/release.sh > "$tmp/out" 2>&1; then fail "released: $why"; fi
  grep -q "$why" "$tmp/out" || fail "no reason given: $why"
  if uploaded; then fail "uploaded: $why"; fi
}

# Nothing public may happen before these are caught.
echo x > stray;                          refuses 'uncommitted'; rm stray
git switch -qc other;                    refuses 'main'; git switch -q main
git commit -q --allow-empty -m two;      refuses 'origin/main'; git push -q origin main
echo old > .github/release-notes.md; git commit -qam notes; git push -q origin main
                                         refuses "release-notes.md"
git revert --no-edit HEAD >/dev/null; git push -q origin main
refuses 'already' RELEASED=1
refuses 'tests' TESTS_FAIL=1
if tagged; then fail 'tagged before everything was checked'; fi

refuses 'recorder' RECORDER_FAILS=1
tagged || fail 'the recorder is built from the tag'
refuses 'path' LEAK="$HOME/secret"

# Run again after a failure, it goes on with the tag it made.
: > "$LOG"
scripts/release.sh > "$tmp/out" 2>&1 || fail 'the release'
grep -q "^package ghcr.io/jmanoj0905/cpp-tutor-recorder@$DIGEST at $(git rev-parse HEAD) in /" "$LOG" || fail 'packaged'
if grep -q "^package .* in $tmp/repo" "$LOG"; then fail 'not a clean checkout'; fi
grep -q '^gh release create v1.2.3 .*--draft.*cpp-tutor-1.2.3-arm64.dmg .*cpp-tutor-1.2.3-arm64.dmg.sha256' "$LOG" || fail 'drafted'
test "$(git worktree list | wc -l)" -eq 1 || fail 'the checkout was left behind'

git commit -q --allow-empty -m three; git push -q origin main
refuses 'another commit'
echo "Release checks passed."
