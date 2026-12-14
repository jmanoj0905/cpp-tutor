# Desktop comparison with the web release

The reference is [the original main at eb2aa6b](https://github.com/jmanoj0905/cpp-tutor/tree/eb2aa6be5fbc5a36ecdcc912d26366664c103dde). The desktop replaces local editing, recording, decoding, playback and inspection. The hosted site, container distribution and VS Code extension remain separate on `legacy-web`.

## What matched on macOS arm64

| Check | Result |
| --- | --- |
| Steps and visible memory on the original 76-case corpus | 4 exact matches, 71 with previously classified differences and one previously recorded improvement. Zero unexplained differences. |
| Output and user calls on 76 runnable recordings | The complete sequence of stdout changes matched. The call check also verifies names, depth, arguments and returns with the exceptions below. |
| Web and Rust analyses on identical decoded inputs | 380 of 380 matched. Each of 76 runnable programs was tested for calls, shapes, graph, heap and DP. |
| Independent recordings for the analyses | 6 exact matches, 51 matching after step alignment, 20 differences. The strict command returns 1. |
| Desktop rendering | 18 Metal captures covering successful playback, compile errors, invalid reads, containers and all analysis views. These are visual checks, not pixel comparisons. |

The corpora differ. The visual comparison includes a compile-error response without a trace. The independent analysis comparison excludes that response, adds two stress cases and includes a single-row compile-error trace. Its 77 cases therefore include 76 executable programs.

## What the learner sees differently

| Cases | Difference |
| --- | --- |
| 2 DP programs | At the first aligned step, seven stairs cells and twelve grid cells are shown as unallocated instead of uninitialized. Subsequent aligned cell values agree. |
| 6 graph and recursion programs | Active nodes can change at a call or scope boundary. In shortestPathDAG the web recording also briefly implies 82,130,317 nodes from a stale storage slot. Rust displays the in-bounds container. |
| 8 list, tree and trie programs | Rust shows constructor parameters including `this`. A new node may appear earlier. This affects call labels, pointer markers, visited nodes and traversal order. |
| 3 call histories | Library frames around `qsort` can be unnamed. The old stack walk split `main` in the statics and STL tree examples. Rust shows one invocation, with the previously missing return value 12 in the tree example. |
| 1 capped Fibonacci run | Both stop at 2,000 displayed steps. Rust omits repeated line stops and reaches 448 calls and 437 returns. The web app reaches 274 calls and 259 returns. A separate recursive implementation verifies both prefixes in order, including depth and return values. This does not establish equality of the 792 unmatched timeline rows. |

The presentation uses native egui widgets and a Tree-sitter editor. CodeMirror extensions, browser handoff and hosted distribution are specific to the web version. The new recorder still uses Linux GCC and Memcheck in Docker. Direct execution on macOS is disabled. The experimental recorder did not demonstrate full memory coverage or a hard memory cap. Streaming and raised trace limits are future work.

## Reproduce the checks

Start with a full Git clone and a running Docker service. Build the desktop using `./install.sh`. Only the reference tests need Node and the legacy tracer. With the adjacent legacy checkout described in the [README](README.md), run from the Rust checkout

```sh
docker build -t cpp-tutor-tracer:dev ../cpp-tutor-web/tracer
scripts/compare-web.sh
```

The script exports the archived frontend into a temporary directory, uses the saved web fixtures and records ten additional programs with the legacy image. A test-only patch represents very large consecutive graph node ranges compactly. The script checks the original per-case counts and output histories, runs the strict analysis comparison, then runs the same-input replay even when the comparison reports differences. It prints the location of both reports and preserves the strict exit status.

To run the full Rust suite, set `CPP_TUTOR_GATE_DIR` to the printed comparison directory. This uses its independent reference recordings.

```sh
export CARGO_TARGET_DIR="$HOME/.cache/cpp-tutor/target"
CPP_TUTOR_DOCKER=1 CPP_TUTOR_GATE=1 cargo test --release --locked --workspace -- --include-ignored
scripts/review-app.sh
```
