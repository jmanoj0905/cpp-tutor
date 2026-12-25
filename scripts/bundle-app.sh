#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"
cargo build --release --locked -p cpp-tutor-app
app="$HOME/.cache/cpp-tutor/dist/cpp-tutor.app"
mkdir -p "$app/Contents/MacOS"
install -m 755 "$CARGO_TARGET_DIR/release/cpp-tutor-app" "$app/Contents/MacOS/cpp-tutor-app"
# JetBrains Mono is compiled into the binary; its licence ships beside it.
mkdir -p "$app/Contents/Resources"
install -m 644 crates/app/assets/fonts/OFL.txt "$app/Contents/Resources/OFL.txt"
# Compiled from AppIcon.icon by .github/workflows/icon.yml.
install -m 644 crates/app/assets/icon/{AppIcon.icns,Assets.car} "$app/Contents/Resources/"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -1)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>cpp-tutor-app</string>
<key>CFBundleIdentifier</key><string>dev.cpp-tutor.desktop</string>
<key>CFBundleName</key><string>CPP-TUTOR</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundleIconName</key><string>AppIcon</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
# Ad-hoc: there is no Developer ID. Without a seal over the whole bundle macOS
# calls a downloaded copy damaged instead of offering Open Anyway.
codesign --force --sign - "$app"
du -sh "$app"
