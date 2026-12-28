#!/bin/bash
# Uses the Linux packages as `student`, on X11 and on Wayland.
#   try-linux.sh deb|appimage|wayland <recorder image>
set -euo pipefail
cd /home/student
# As private as a system makes a user's files. The pictures are for all.
umask 077
trap 'kill $(jobs -p) 2>/dev/null || true; chmod -R a+rX /tmp/out/* 2>/dev/null || true' EXIT
case $1 in
  deb) app=/usr/bin/cpp-tutor-app ;;
  wayland) app=/usr/bin/cpp-tutor-app ;;
  appimage)
    app=$(echo dist/*.AppImage)
    # As a download, it has to be allowed to run first.
    chmod +x "$app" ;;
esac
if [[ $1 = wayland ]]; then
  XDG_RUNTIME_DIR=$(mktemp -d)
  export XDG_RUNTIME_DIR WAYLAND_DISPLAY=try
  unset DISPLAY
  weston --backend=headless --socket=try --width=1400 --height=1000 --idle-time=0 \
    > /tmp/out/weston.log 2>&1 &
  sleep 3
  python3 scripts/try-app.py "$app" /tmp/out/wayland "$2"
else
  xvfb-run -a -s "-screen 0 1400x1000x24" \
    python3 scripts/try-app.py "$(realpath "$app")" "/tmp/out/$1" "$2"
fi
