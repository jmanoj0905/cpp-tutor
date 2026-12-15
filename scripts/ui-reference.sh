#!/bin/bash
# Capture the web reference for the UI parity check: screenshots and scenes of
# the last web release (legacy-web at eb2aa6b) for every case in
# tests/ui-parity/cases.json, plus the computed :root tokens.
#
#   scripts/ui-reference.sh [--rebuild] [case-id ...]
#
# Output in $HOME/.cache/cpp-tutor/ui-parity/:
#   web/<case>.{png,json}   web-tokens.json
# Kept between runs (rebuilt with --rebuild):
#   site/   the built frontend (dist/)
#   tool/   a minimal puppeteer-core install; the browser is the system Chrome
#   fonts/  the Google Fonts stylesheet and woff2 files the site loads
# Everything else (the exported frontend and its node_modules) lives in a
# temporary directory that is removed on exit.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
base=eb2aa6be5fbc5a36ecdcc912d26366664c103dde
puppeteer_version=25.17.0
fonts_css='https://fonts.googleapis.com/css2?family=JetBrains+Mono:wght@400;500;700&display=swap'
# Google serves woff2 only to a browser it recognises.
chrome_ua='Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36'
cache="$HOME/.cache/cpp-tutor/ui-parity"

rebuild=0
cases=()
for arg in "$@"; do
  case "$arg" in
    --rebuild) rebuild=1 ;;
    -*) echo "usage: $0 [--rebuild] [case-id ...]" >&2; exit 2 ;;
    *) cases+=("$arg") ;;
  esac
done

mkdir -p "$cache"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# npm's cache lives in the temp dir too, so nothing persists in ~/.npm.
export npm_config_cache="$work/npm-cache"

if [[ $rebuild == 1 ]]; then
  rm -rf "$cache/site" "$cache/tool" "$cache/fonts"
fi

if [[ ! -f $cache/site/index.html ]]; then
  echo "Building the web frontend at ${base:0:7}"
  git archive "$base" frontend | tar -x -C "$work"
  (cd "$work/frontend" && npm ci --no-audit --no-fund && npm run build)
  rm -rf "$cache/site"
  mv "$work/frontend/dist" "$cache/site"
  rm -rf "$work/frontend"
fi

if [[ ! -f $cache/tool/node_modules/puppeteer-core/package.json ]]; then
  echo "Installing puppeteer-core $puppeteer_version (no browser download)"
  mkdir -p "$work/tool"
  (cd "$work/tool" && echo '{"private":true}' > package.json &&
    PUPPETEER_SKIP_DOWNLOAD=1 npm install --no-audit --no-fund --no-package-lock \
      "puppeteer-core@$puppeteer_version")
  rm -rf "$cache/tool"
  mv "$work/tool" "$cache/tool"
fi

if [[ ! -f $cache/fonts/css2.css ]]; then
  echo "Vendoring JetBrains Mono from Google Fonts"
  mkdir -p "$work/fonts"
  curl -fsSL -A "$chrome_ua" "$fonts_css" -o "$work/fonts/css2.css"
  grep -o 'https://fonts.gstatic.com/[^)]*' "$work/fonts/css2.css" | sort -u | while read -r url; do
    rel=${url#https://fonts.gstatic.com/}
    mkdir -p "$work/fonts/gstatic/$(dirname "$rel")"
    curl -fsSL "$url" -o "$work/fonts/gstatic/$rel"
  done
  rm -rf "$cache/fonts"
  mv "$work/fonts" "$cache/fonts"
fi

node "$root/scripts/ui-parity/capture.cjs" --out "$cache" "${cases[@]+"${cases[@]}"}"
# The tokens are also test data: crates/app/tests/theme.rs checks Theme against them.
cp "$cache/web-tokens.json" "$root/crates/app/tests/data/web-tokens.json"
du -sh "$cache/site" "$cache/tool" "$cache/fonts"
