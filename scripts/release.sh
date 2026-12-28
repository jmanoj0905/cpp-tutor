#!/bin/bash
# Release the version in crates/app/Cargo.toml from this Mac: check, tag, wait
# for GitHub to build the recorder and the Windows and Linux packages, package
# the Mac app and draft the release.
# After a failure, fix the cause and run it again: it goes on from the tag.
# Arguments go to `gh release create`: --prerelease for one.
# Without a Mac at hand: gh workflow run release.yml --ref v<version>
set -euo pipefail
cd "$(dirname "$0")/.."
die() { echo "$*" >&2; exit 1; }
recorder=ghcr.io/jmanoj0905/cpp-tutor-recorder
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -1)
tag="v$version"
head=$(git rev-parse HEAD)

[[ $(uname -sm) = "Darwin arm64" ]] || die "Releases are built on an Apple Silicon Mac."
[[ -z $(git status --porcelain) ]] || die "There are uncommitted changes."
[[ $(git branch --show-current) = main ]] || die "Switch to main first."
git fetch -q --tags origin main
[[ $head = $(git rev-parse refs/remotes/origin/main) ]] || die "main and origin/main differ. Push or pull first."
grep -qF "What's new in $version" .github/release-notes.md \
  || die "release-notes.md does not say what's new in $version."
if gh release view "$tag" >/dev/null 2>&1; then
  die "$tag is already released or drafted."
fi
tagged=$(git rev-parse -q --verify "refs/tags/$tag^{commit}" || true)
[[ -z $tagged || $tagged = "$head" ]] || die "$tag is on another commit."

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"
cargo fmt --all -- --check || die "Run cargo fmt --all first."
cargo test --release --locked --workspace || die "The tests failed. Nothing was tagged."

# From here on it is public: the tag makes release.yml push the recorder.
[[ -n $tagged ]] || git tag "$tag"
git push -q origin "refs/tags/$tag"

# A clean checkout with its own target folder (about 700 MB, removed below):
# the app is exactly the tagged commit, and holds no path of this Mac's user.
work=$(mktemp -d /tmp/cpp-tutor-release.XXXXXX)
trap 'git worktree remove --force "$work/src" 2>/dev/null || true; rm -rf "$work"' EXIT
git worktree add -q --detach "$work/src" "$tag"
export CARGO_TARGET_DIR="$work/target"
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
# While GitHub builds the recorder. Its digest then only rebuilds our crates.
(cd "$work/src" && cargo build --release --locked -p cpp-tutor-app)

echo "Waiting for the recorder image and the Windows and Linux packages..."
run=
for _ in {1..30}; do
  run=$(gh run list --workflow release.yml --event push --branch "$tag" --commit "$head" \
    --limit 1 --json databaseId --jq '.[0].databaseId // empty')
  [[ -z $run ]] || break
  sleep 5
done
[[ -n $run ]] || die "GitHub did not start the recorder build for $tag."
gh run watch "$run" --exit-status >/dev/null \
  || die "A build on GitHub failed. See: gh run view $run --log-failed. Then: gh run rerun $run --failed"
gh run download "$run" --name recorder-digest --dir "$work"
digest=$(<"$work/digest")
[[ $digest =~ ^sha256:[0-9a-f]{64}$ ]] || die "Not a recorder digest: $digest"
mkdir "$work/packages"
gh run download "$run" --pattern 'package-*' --dir "$work/packages"

# Only this image speaks this app's protocol, so it is pinned.
(cd "$work/src" && CPP_TUTOR_RECORDER_IMAGE="$recorder@$digest" scripts/package-dmg.sh)
dist="$HOME/.cache/cpp-tutor/dist"
if grep -qaF "$HOME" "$dist/cpp-tutor.app/Contents/MacOS/cpp-tutor-app"; then
  die "The app holds a path of this Mac's user. Nothing was uploaded."
fi
# All that people download, side by side, and one list of their checksums.
assets="$work/assets"
mkdir "$assets"
mv "$work"/packages/*/* "$assets/"
cp "$dist/cpp-tutor-$version-arm64.dmg" "$assets/"
sums="cpp-tutor-$version-sha256.txt"
(cd "$assets" && for a in windows-{x64,arm64}{-setup.exe,.zip} linux-{x64,arm64}{.deb,.AppImage}; do
  [[ -f cpp-tutor-$version-$a ]] || die "GitHub made no cpp-tutor-$version-$a."
done && shasum -a 256 -- * > "$work/$sums")
gh release create "$tag" --verify-tag --draft --title "CPP-TUTOR $version" \
  --notes-file .github/release-notes.md "$assets"/* "$work/$sums" "$@"
echo "Drafted $tag. Test the downloads, then: gh release edit $tag --draft=false"
