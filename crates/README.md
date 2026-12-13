# Rust crates

- `tracelog` — the recorder's binary log format (`tracelog/FORMAT.md`): writer and reader.
- `engine` — replays a log against the program's DWARF and builds the visible steps and their visual model.
- `jsonv` — a small JSON reader for tests and the gate. The engine never builds JSON trees.
- `cli` — the `cpp-tutor` binary: `record`, `gate`, `show`, `bench`.

Every cargo command uses `CARGO_TARGET_DIR=$HOME/.cache/cpp-tutor/target`.

## Tests

`cargo test --workspace` runs everything that needs nothing but the repo.
Tests that need Docker or the gate's goldens are `#[ignore]`d, so a plain
run lists them as ignored rather than passing them silently:

| env var | needs | tests |
|---|---|---|
| `CPP_TUTOR_DOCKER=1` | the recorder image `cpp-tutor-recorder:dev` (`docker build -t cpp-tutor-recorder:dev recorder/`) | `cli/tests/record.rs`, `show.rs`, `live_engine.rs` |
| `CPP_TUTOR_GATE=1` | the recorder image, plus the goldens in `$HOME/.cache/cpp-tutor/goldens` (see the `gate` module docs in `cli/src/gate.rs`) | `cli/tests/improvements.rs` (pinned IMPROVEMENT rows and the pinned per-case class counts in `cli/tests/data/gate-counts.txt`) |

Run them all:

```sh
CPP_TUTOR_DOCKER=1 CPP_TUTOR_GATE=1 cargo test --workspace -- --include-ignored
```

or only the ignored ones with `-- --ignored`. An ignored test run without its
env var fails and names the variable it needs.

When the gate's class counts change on purpose, explain the change, then
re-pin the table: a full `cargo run -p cpp-tutor-cli -- gate` writes the
current table to `$HOME/.cache/cpp-tutor/gate-counts.txt`, which you copy to
`crates/cli/tests/data/gate-counts.txt`.

## Analysis comparisons

Generate the old-pipeline traces for the extras as described in
`cli/src/gate.rs`. Then run these commands from the repository root.

```sh
(
  cd frontend
  EXPORT_ANALYSES_DIR="$HOME/.cache/cpp-tutor/goldens/analyses" \
    EXTRAS_DIR="$HOME/.cache/cpp-tutor/extras" \
    OVERRIDES_DIR=../tracer/equivalence/overrides \
    npx vitest run tests/exportAnalyses.test.ts
)
cargo run -p cpp-tutor-cli -- gate --analyses
cargo run -p cpp-tutor-cli -- gate --analyses --kind calls --only fib,fib18
```

The gate checks each trace for `calls`, `shapes`, `graph`, `heap` and `dp`.
Unclassified differences and failed comparisons return exit code 1.
The report goes to `~/.cache/cpp-tutor/gate-report.md`. A compile error
without a trace has no analysis reference.

To isolate analysis logic from recorder differences, export both the visual
and analysis references, then run the full gate with dumps enabled.

```sh
cargo run --release -p cpp-tutor-cli -- gate --analyses --dump
(
  cd frontend
  ANALYSIS_REPLAY_DIR="$HOME/.cache/cpp-tutor/engine" \
    npx vitest run tests/analysisReplay.test.ts
)
```

The replay runs the web analyses on the desktop's decoded steps and compares
their outputs with Rust. Run it even if the independent gate reports `DIFF`.
A passing replay leaves the independent gate result unchanged. Under
`~/.cache/cpp-tutor/engine/`, the inputs go into `analysis-inputs`, the Rust
outputs into `analyses` and the web outputs into `ts-replay`.

The release CLI's `bench` command also measures calls, shapes and graph
history, DP detection, reads and cones, per-step views, and total background
work. Analysis timings are medians across five fresh sessions per recording.
The per-step column uses the slowest view in each session.

Maps use sorted key-value pairs and sets use sorted arrays. For edge lists
above 100,000 nodes the exporter stores an empty `nodes` array and an
`implicitNodeCount`. Each omitted node has the decimal index as both id
and label. This preserves the transient 82,130,317-node scene at index 153
of `graph__shortestPathDAG` without allocating every node.

The default steps and memory gate retains its pinned Phase 2 corpus.
The analysis gate also includes `dp_realloc` and `fib18`. To inspect those
with the visual gate, export their visual references and run
`gate --only dp_realloc,fib18`. Both recorders cap `fib18` at 2,000 steps
at different execution points. That comparison currently reports `DIFF`.

## macOS desktop

The desktop window uses egui and wgpu with Metal. Install Rust, the Xcode
command line tools and Docker Desktop or OrbStack. Start Docker, then run
`scripts/run-app.sh` from the repository root. It builds the recorder image
if missing, bundles an unsigned release build and opens it. To build only,
use `scripts/bundle-app.sh`. The bundle is in
`~/.cache/cpp-tutor/dist/cpp-tutor.app`.

The `runner` crate compiles and records C17 or C++17 in Docker. Every
program uses Docker in this version. No user program runs directly on the
Mac. The runner starts one container in the background, disables its network,
mounts a per-instance scratch directory and removes the container on normal
exit. Repeated runs can reuse the recording. Completed runs under
`~/.cache/cpp-tutor/runs` have a 500 MiB cache budget. The `engine` crate
indexes the recording and `layout` computes geometry without a window.

Open a file or paste code and select C or C++. Standard input is empty.
Cmd+Enter starts or restarts a recording. Esc closes the top popup, cancels
recording or returns from playback to the editor. The code stays read-only
during playback. Select **Save** to export the editor contents.

| Control | Action |
| --- | --- |
| Left / Right, Home / End | Step or go to either end |
| Click a line number | Toggle a breakpoint. A hollow circle marks a line the program never reached |
| Shift+Left / Shift+Right | Jump to a breakpoint, or step once if none remains in that direction |
| Cmd+K or Cmd+Shift+K | Search commands, change font or line numbers, or enter a step number |
| ? outside the editor | Show shortcuts |
| Blue arrows on a string or string sequence | Toggle character view |
| Drag the vertical divider | Resize the two panes |

Settings and recent commands live in
`~/Library/Application Support/cpp-tutor/settings.json`. The app records
source and output in the local run cache. Avoid pasting secrets.

### Review and measurements

Run from the repository root after building the bundle. These commands open
temporary Metal windows and close them automatically. Screenshots read the
app's own render target and never capture other windows.

```sh
app="$HOME/.cache/cpp-tutor/dist/cpp-tutor.app/Contents/MacOS/cpp-tutor-app"
"$app" --shot stl/iterator --step 5 --out /tmp/iterator.png
scripts/review-app.sh
"$app" --bench
"$app" --bench --large-window
"$app" --bench-grid
for i in 1 2 3 4 5; do "$app" --launch-probe; done
```

During playback, press T to switch between memory and the call tree.
Use the tabs for the call log, shapes, graph and DP views. Click to inspect
without seeking. Open a priority queue's heap tree from memory. DP and raw
display choices persist in `~/Library/Application Support/cpp-tutor/dp-chips.json`.

The screenshot command accepts a fixture name or source path. Steps start at
one. Use `--view calls|log|shapes|graph|heap|dp` to capture an analysis
instead of the default memory view. The review script saves eighteen PNGs under
`~/.cache/cpp-tutor/shots`. The benchmark replays every visible step of six
fixtures after recording each in a warm container with cache reuse disabled.
Default window size is 1280×800 points. The large window is 1440×900 points.
The grid benchmark changes 10,000 visible digits per frame. It tests the
renderer separately from the normal memory layout.

Timings end at the last wgpu paint callback. They include waiting for a
render target and exclude display scanout. The prepare time is measured
before the render target is acquired. Launch starts at entry to main.
Memory is a resident size sample after each replay. Benchmarks use default
settings and leave the user's preferences unchanged.
