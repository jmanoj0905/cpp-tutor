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
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>cpp-tutor-app</string>
<key>CFBundleIdentifier</key><string>dev.cpp-tutor.desktop</string>
<key>CFBundleName</key><string>CPP-TUTOR</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
du -sh "$app"
