#!/bin/bash
# Capture from the app's own render target. Numbers are one-based visible
# steps. Match source lines and events across the two recorders.
set -euo pipefail
cd "$(dirname "$0")/.."
app="$HOME/.cache/cpp-tutor/dist/cpp-tutor.app/Contents/MacOS/cpp-tutor-app"
shots="$HOME/.cache/cpp-tutor/shots"
mkdir -p "$shots"
while read -r fixture step name; do
  "$app" --shot "$fixture" --step "$step" --out "$shots/$name.png"
done <<'CASES'
stl/adaptor 6 stl-adaptor
stl/deque 5 stl-deque
stl/node-containers 15 stl-node-containers
stl/structlike 6 stl-structlike
stl/vector-of-strings 7 stl-vector-of-strings
stl/iterator 5 stl-iterator
stl/vector-bool 8 stl-vector-bool
stl/iterator 7 stl-iterator-8
ub/invalid-read 4 ub-invalid-read-5
recursion/nqueens 117 recursion-nqueens
dp/compile-error 1 dp-compile-error
graph/shortestPathDAG 240 graph-shortestPathDAG
CASES

# `shapes` and `dp` capture Memory, where the shape panel and the DP table
# now draw inline; the heap-tree popup is covered by the stl-adaptor-heaptree
# parity case.
while read -r fixture step view; do
  "$app" --shot "$fixture" --step "$step" --view "$view" --out "$shots/native-$view.png"
done <<'CASES'
recursion/fib 20 calls
recursion/fib 31 log
shapes/list-reverse 22 shapes
graph/dijkstra 61 graph
dp/edit-distance 36 dp
CASES
