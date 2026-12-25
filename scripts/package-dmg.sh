#!/bin/bash
# Build the app and pack it as dist/cpp-tutor-<version>-arm64.dmg.
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/bundle-app.sh
dist="$HOME/.cache/cpp-tutor/dist"
app="$dist/cpp-tutor.app"
codesign --verify --strict "$app"
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"
cp LICENSE "$stage/LICENSE.txt"
ln -s /Applications "$stage/Applications"
dmg="$dist/cpp-tutor-$version-arm64.dmg"
rm -f "$dmg"
hdiutil create -quiet -volname CPP-TUTOR -srcfolder "$stage" -format UDZO "$dmg"
hdiutil verify -quiet "$dmg"
(cd "$dist" && shasum -a 256 "${dmg##*/}" > "${dmg##*/}.sha256")
echo "$dmg"
