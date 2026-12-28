#!/bin/bash
# Build the app and pack it as a .deb and an AppImage in dist/, for the kind
# of computer this runs on. Needs dpkg-deb, mksquashfs and curl. The oldest
# Linux it then runs on is the one it was built on.
set -euo pipefail
cd "$(dirname "$0")/.."
case $(uname -m) in
  x86_64) arch=x64 deb=amd64 machine=x86_64
    runtime=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64) arch=arm64 deb=arm64 machine=aarch64
    runtime=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "Not built for $(uname -m)." >&2; exit 1 ;;
esac
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cpp-tutor/target}"
cargo build --release --locked -p cpp-tutor-app
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -1)
dist="${DIST:-$HOME/.cache/cpp-tutor/dist}"
mkdir -p "$dist"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

root="$stage/root"
install -Dm755 -s "$CARGO_TARGET_DIR/release/cpp-tutor-app" "$root/usr/bin/cpp-tutor-app"
install -Dm644 packaging/cpp-tutor.desktop "$root/usr/share/applications/cpp-tutor.desktop"
install -Dm644 crates/app/assets/icon/logo-256.png \
  "$root/usr/share/icons/hicolor/256x256/apps/cpp-tutor.png"
install -Dm644 crates/app/assets/icon/logo.svg \
  "$root/usr/share/icons/hicolor/scalable/apps/cpp-tutor.svg"
# JetBrains Mono is compiled into the program; its licence ships beside it.
install -Dm644 LICENSE "$root/usr/share/doc/cpp-tutor/copyright"
install -Dm644 crates/app/assets/fonts/OFL.txt "$root/usr/share/doc/cpp-tutor/OFL.txt"

# An AppImage is its runtime and a file system, one after the other.
cp -R "$root" "$stage/AppDir"
ln -s usr/bin/cpp-tutor-app "$stage/AppDir/AppRun"
ln -s usr/share/applications/cpp-tutor.desktop "$stage/AppDir/cpp-tutor.desktop"
ln -s usr/share/icons/hicolor/256x256/apps/cpp-tutor.png "$stage/AppDir/cpp-tutor.png"
ln -s cpp-tutor.png "$stage/AppDir/.DirIcon"
curl -fsSLo "$stage/runtime" \
  "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$machine"
echo "$runtime  $stage/runtime" | sha256sum --quiet -c
mksquashfs "$stage/AppDir" "$stage/fs" -root-owned -noappend -comp zstd -quiet -no-progress
image="$dist/cpp-tutor-$version-linux-$arch.AppImage"
cat "$stage/runtime" "$stage/fs" > "$image"
chmod 755 "$image"

mkdir "$root/DEBIAN"
# glibc is what this was built against. The window libraries are opened while
# it runs, so nothing but this list asks for them.
glibc=$(ldd --version | sed -n '1s/.* //p')
cat > "$root/DEBIAN/control" <<CONTROL
Package: cpp-tutor
Version: $version
Architecture: $deb
Maintainer: jmanoj0905 <jmanoj0905@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= $glibc), libgcc-s1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libwayland-client0, libwayland-egl1, libegl1, libvulkan1
Recommends: mesa-vulkan-drivers, xdg-desktop-portal, zenity
Suggests: docker.io | docker-ce | docker-desktop
Section: devel
Priority: optional
Homepage: https://github.com/jmanoj0905/cpp-tutor
Description: Step through C and C++ programs and see their memory
 Shows the stack, heap, pointers, output and memory errors of a C17 or C++17
 program one step at a time. Programs run inside Docker, which is needed.
CONTROL
dpkg-deb --build --root-owner-group "$root" "$dist/cpp-tutor-$version-linux-$arch.deb"
ls -l "$dist"
