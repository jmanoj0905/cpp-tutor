#!/bin/sh
# Counts each program's first #include across the fixture and equivalence
# corpora, by language, most common first, with a running share of
# programs. recorder/Dockerfile precompiles the set that covers >= 90%.
#
#   scripts/first-includes.sh [dir...]   (default: tests/fixtures tests/equivalence)
set -eu
cd "$(dirname "$0")/.."
[ $# -gt 0 ] || set -- tests/fixtures tests/equivalence
find "$@" -type f \( -name '*.c' -o -name '*.cpp' \) | sort | while read -r f; do
  case $f in *.c) lang=c ;; *) lang=cpp ;; esac
  inc=$(grep -m1 -E '^[[:space:]]*#[[:space:]]*include[[:space:]]*[<"]' "$f" \
        | sed -E 's/^[[:space:]]*#[[:space:]]*include[[:space:]]*//; s/[[:space:]].*//')
  echo "$lang ${inc:-(none)}"
done | sort | uniq -c | sort -rn | awk '
  { n[NR] = $1; line[NR] = $2 " " $3; total += $1 }
  END { for (i = 1; i <= NR; i++) { run += n[i]; printf "%5d  %-24s %5.1f%%\n", n[i], line[i], 100 * run / total } }'
