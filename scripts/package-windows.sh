#!/bin/bash
# Build the app and pack it as an installer and a zip in dist/, for x64 (the
# default) or arm64. Runs in Git Bash on Windows, with Inno Setup 6.
set -euo pipefail
cd "$(dirname "$0")/.."
arch=${1:-x64}
case $arch in
  x64) target=x86_64-pc-windows-msvc ;;
  arm64) target=aarch64-pc-windows-msvc ;;
  *) echo "x64 or arm64, not $arch" >&2; exit 1 ;;
esac
root=$(cygpath -m "$PWD")
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
rustup target add "$target"
cargo build --release --locked -p cpp-tutor-app --target "$target"

APP_VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -1)
APP_ARCH=$arch
APP_DIST=${DIST:-$root/dist}
APP_STAGE=$APP_DIST/stage-$arch
rm -rf "$APP_STAGE"
mkdir -p "$APP_STAGE"
cp "$CARGO_TARGET_DIR/$target/release/cpp-tutor-app.exe" "$APP_STAGE/"
# JetBrains Mono is compiled into the program; its licence ships beside it.
cp LICENSE "$APP_STAGE/LICENSE.txt"
cp crates/app/assets/fonts/OFL.txt "$APP_STAGE/OFL.txt"
# Inno Setup is a Windows program: it takes these with backslashes.
APP_DIST=$(cygpath -w "$APP_DIST")
APP_STAGE=$(cygpath -w "$APP_STAGE")
export APP_VERSION APP_ARCH APP_DIST APP_STAGE
"${ISCC:-/c/Program Files (x86)/Inno Setup 6/ISCC.exe}" -Qp packaging/windows.iss
powershell -NoProfile -Command 'Compress-Archive -Force -Path "$env:APP_STAGE\*" -DestinationPath "$env:APP_DIST\cpp-tutor-$env:APP_VERSION-windows-$env:APP_ARCH.zip"'
rm -rf "$(cygpath -u "$APP_STAGE")"
ls -l "$(cygpath -u "$APP_DIST")"
