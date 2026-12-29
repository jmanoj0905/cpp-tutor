# Rust crates

- `tracelog` — the recorder's binary log format (`tracelog/FORMAT.md`): writer and reader.
- `engine` — replays a log against the program's DWARF and builds the visible steps and their visual model.
- `jsonv` — a small JSON reader for tests and the gate. The engine never builds JSON trees.
- `cli` — the `cpp-tutor` binary: `record`, `gate`, `show`, `bench`.

- `runner` manages Docker, cancellation and the recording cache.
- `layout` computes geometry without a UI.
- `app` draws the desktop using egui and wgpu, on macOS, Windows and Linux.

For the commands below, run `export CARGO_TARGET_DIR="$HOME/.cache/cpp-tutor/target"` first.

## Tests

`cargo test --release --locked --workspace` runs the offline suite. The Docker and reference checks are opt-in. See the [comparison instructions](../MIGRATION.md) to generate references, then set `CPP_TUTOR_GATE_DIR` to the directory printed by `scripts/compare-web.sh`. Without an override the CLI looks in `~/.cache/cpp-tutor`.

```sh
CPP_TUTOR_DOCKER=1 CPP_TUTOR_GATE=1 cargo test --release --locked --workspace -- --include-ignored
cargo run --release --locked -p cpp-tutor-cli -- gate
cargo run --release --locked -p cpp-tutor-cli -- gate --analyses --kind calls --only fib,fib18
```

The default gate compares step sequences and memory. It also writes `gate-counts.txt` in the comparison directory. The full suite checks this against `cli/tests/data/gate-counts.txt`. Investigate any change before updating the baseline.

## Analysis comparisons

`scripts/compare-web.sh` runs both the strict comparison and a replay on identical decoded steps. The strict comparison checks call trees, shapes, graph scenes, heap trees and DP tables against independently recorded traces. It returns 1 for unclassified differences or failed comparisons. A passing replay leaves that verdict unchanged.

The test helpers in `tests/reference/` run in an exported copy of the web release. Under the comparison directory, `engine/analysis-inputs` holds decoded steps, `engine/analyses` holds the Rust results and `engine/ts-replay` holds the web results. No test helper is packaged in the app.

`bench --stages [--warm|--cold] [--runs n] [file...]` times each stage of a
recording (median and p95 over `--runs`, default 5), from the record request
to `first_model`. It runs the six timing fixtures plus `fib18` and
`dp_realloc`. `--warm` (the default) records each run as a cache miss in one
warm container, after a discarded warm-up run. `--cold` starts a fresh
container for every sample. `record.sh` writes the guest stages to the run
dir's `timings` file.

`bench --scale [--limits legacy|raised] [file...]` runs the long programs in
`tests/scale` at the raised limits and prints the log size per step, how fast
the engine keeps up with a growing log, opening, jumping between far apart
steps, each whole-trace analysis, and memory. `app/tests/long_runs.rs` times
the window on the same programs: the first step while recording, frames in
every view, when the call tree and the other analyses are in, and how soon
they end once the run is left. Two of the programs are recursions:
`runaway.cpp` never reaches its base case, and `fib22.cpp` makes 57,313 calls.

The release CLI's `bench` command also measures calls, shapes and graph
history, DP detection, reads and cones, per-step views, and total background
work. Analysis timings are medians across five fresh sessions per recording.
The per-step column uses the slowest view in each session.

Maps use sorted key-value pairs and sets use sorted arrays. For edge lists
above 100,000 nodes the exporter stores an empty `nodes` array and an
`implicitNodeCount`. Each omitted node has the decimal index as both id
and label. This preserves the transient 82,130,317-node scene at index 153
of `graph__shortestPathDAG` without allocating every node.

`gate`, `--shot` and `--dump-scene` always use the site's limits, 2,000 shown
steps out of 30,000 recorded. `record`, `show` and the app use the raised
ones, 200,000 out of 3,000,000; `--limits legacy|raised`, or `--max-steps n`
and `--display-cap n`, choose others.

The default steps and memory gate retains its pinned Phase 2 corpus.
The analysis gate also includes `dp_realloc` and `fib18`. To inspect those
with the visual gate, run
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

Open a file or paste code and select C or C++. A program that reads input gets a field for it under the code.
Where this says Cmd, Windows and Linux use Ctrl.
Cmd+Enter starts or restarts a recording. Esc closes the top popup, stops a
recording and keeps its steps. Cmd+E returns from playback to the editor. The code stays read-only
during playback. Select **Save** to export the editor contents.

| Control | Action |
| --- | --- |
| Left / Right, Home / End | One step back or forward, or go to either end |
| Down / Up | Step over a call, or out of it |
| Click a source line | Toggle a breakpoint. A hollow circle marks a line the program never reached |
| Rest on a line that is cut | Show all of it |
| Shift+Left / Shift+Right | Jump to the previous or next breakpoint hit |
| Cmd+O, Cmd+S, Cmd+Shift+S | Open, save, save as |
| Rest on a name in the code | Show its value at this step |
| Click a reference | Show or hide its address |
| Cmd+K or Cmd+Shift+K | Search commands, change font or line numbers, or enter a step number |
| ? outside the editor | Show shortcuts |
| Blue arrows on a string or string sequence | Toggle character view |
| Drag a divider | Resize the two panes or change the height of stdout |

**Record ahead while typing** (on by default; toggle it from the command
palette): after a pause in typing (`recordAheadDelayMs`, default 400) the app
records the editor's contents in the background, so Visualize usually opens
a cached run or adopts one still recording. Nothing changes on screen until
Visualize. A background run stops after 15 s unless Visualize adopts it.

**Steps while recording**: a run that takes longer than a moment shows its
steps as they arrive. The controls work at once. A run stops at 200,000
steps, or at 2,500 calls open at once. `maxSteps` and `displayCap` in the
settings file lower the limits.

**How a run is analysed**: when the recording ends, a background thread reads
the whole run.

1. The call tree comes first, and can be used while the rest goes on.
2. Four passes then run side by side: linked shapes, graphs, DP arrays and DP
   maps. A pass is skipped when it cannot find anything: shapes when the
   program never allocates, DP maps when no type is a map.
3. Last, each DP table's reads and dependencies are worked out, one table
   after another.

Once this has run for 300 ms, `Analysing…` stands after the tabs until it is
done. Editing, rerunning or closing the run stops it, and nothing half done
is kept.

Most of the time goes into decoding the program's variables at every step.
While the same calls are open, a pass rewrites only the numbers that changed,
and decodes everything again when a pointer, a size or a heap block did. At a
call or a return it keeps the callers' frames and decodes only the others, so
the cost hardly grows with the depth of a recursion. That works for plain
data only: with a pointer or a container in the globals or in an open frame,
every call and return decodes all frames again.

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
"$app" --bench --record-ahead
for i in 1 2 3 4 5; do "$app" --launch-probe; done
```

`"$app" --dump-scene <case-id> --out <dir> [--scale 1|2]` renders one case
of `tests/ui-parity/cases.json` (run from the repository root) and writes
`<case-id>.png` and the UI parity scene `<case-id>.json`.
`scripts/ui-parity.sh [--only <prefix,...>]` dumps every case into
`~/.cache/cpp-tutor/ui-parity/desktop/` and compares them with the
reference scenes (`cpp-tutor ui-diff`, review page `report.html`).

#### UI parity check

`scripts/ui-parity.sh` checks that the app still draws what it drew when its
reference scenes were accepted. It rebuilds the bundle, renders every case in
`tests/ui-parity/cases.json` with `--dump-scene`, and runs `cpp-tutor ui-diff`
against `tests/ui-parity/reference/`. Each case is a fixture at one execution
point, optionally after clicks, keys or a drag: 28 cases at 1440×900 points
and the same 28 again, ids ending `@1280`, at 1280×800. A scene is every
visible box with a logical id (`topbar.run`, `frame[0:main]/dp/[3]`,
`tree.node[3]`), its rectangle, fill, border, text, font, opacity and
stacking. `ui-diff` compares them within ±1 pt (2 pt of width for text) and
exact colours and fonts.

`~/.cache/cpp-tutor/ui-parity/desktop/<case>.{json,png}` and the review page
`report.html` beside it are rewritten on every run. After a meant change,
look at the screenshots, run `scripts/ui-parity.sh --accept` and commit the
new reference with the change.

It exits 0 when every difference is classified, 1 when any is
unclassified, an allowlist entry is stale or too broad, or a dump cannot
reach its case's state, and 2 when a dump fails in any other way. A dump,
shot or benchmark whose window closes before it finishes (the app quit, or
the Mac slept) prints `ERROR dump interrupted` (`ERROR run interrupted`)
and exits 1, so it can never pass as an empty success.
`--only code.,vcr.` limits the comparison to nodes whose id starts with
one of the comma-separated prefixes, in every case, so one area (the code
pane, the VCR, `frame[`, `tree.`) can be checked on its own. Allowlist
entries whose id cannot fall under those prefixes are then skipped rather
than reported stale or miscounted. All cases are still dumped.

`tests/ui-parity/allowed.json` can list differences that are meant without
accepting them; it is empty. Each entry has a `case` (or `*`), a `kind` (`Geometry`, `Paint`, `Text`,
`Type`, `Missing`, `Extra`, `Stacking`), an `id`, a plain `reason` and the
`test` that pins the desktop's behaviour. The `id` is exact, `prefix/**`
for a node and its subtree, or `name[*]` for every index of one family
(`vcr.mark[*]`). An entry that matches nothing is stale, and one that
covers more than 20 nodes in a case is too broad; both fail the run. An
entry may instead carry `count: N`, the exact number of diffs it must
classify in its case (fewer, more or none fail), so a Geometry and a
Missing entry over one family pin the desktop's own number of marks.
`ui-diff` accepts `count` only on a single case and a `name[*]` family, and
only for nodes whose number follows from something pinned elsewhere, such
as one VCR mark per step with step counts pinned by
`crates/cli/tests/data/gate-counts.txt`. A `Text` entry may carry
`digits: true`: it then takes a diff only when both texts are equal once
every run of digits reads `#`, so the wording stays pinned while step
numbers differ. Every entry's `test` (`file › fn`, `;`-separated) must name
a function that exists in that file; a unit test checks it. See
`tests/ui-parity/README.md` for the case format and `behaviour.md` for the
interaction inventory, each behaviour with its desktop test.

#### Regenerating goldens

The analysis gate reads golden models of the old site from
`~/.cache/cpp-tutor/goldens` (or `CPP_TUTOR_GATE_DIR`).
`scripts/compare-web.sh` regenerates them in a new
`~/.cache/cpp-tutor/comparison.XXXXXXXX/` directory from the site at
`eb2aa6b`; point `~/.cache/cpp-tutor/goldens` at its `goldens/` or set
`CPP_TUTOR_GATE_DIR` to the printed directory. It needs the
`cpp-tutor-recorder:dev` and `cpp-tutor-tracer:dev` Docker images. If the
legacy tracer cannot be built, wrap the published image (1.79 GB) so it
runs as the original did and stack addresses match:

```sh
docker pull ghcr.io/jmanoj0905/cpp-tutor:latest
printf '%s\n' 'FROM ghcr.io/jmanoj0905/cpp-tutor:latest' 'USER root' \
  'WORKDIR /opt/tracer' \
  'ENTRYPOINT ["env","-u","CPP_TUTOR_TRACER","-u","CPP_TUTOR_STATIC"]' |
  docker build -t cpp-tutor-tracer:dev -
```

Remove both images afterwards (`docker rmi cpp-tutor-tracer:dev
ghcr.io/jmanoj0905/cpp-tutor:latest`) if disk is short.

During playback, press T to switch between Memory and Call Tree (whose
tree / log strip switches to the call log); a Graph tab appears for
graph-shaped programs. Shapes draw at the top of the heap pane. Every variable
starts as a plain array or list; its chips show it as a DP table (`dp`), a
heap's tree (`tree`) or a string's characters (`chars`), in its own box. Click
to inspect without seeking; Esc closes an inspector. These choices, and the
functions folded by hand, last until the program runs again.

The reference scenes and every scripted picture are of the light theme;
`--theme dark` asks for the dark one. `scripts/ui-dark.py`, run after
`scripts/ui-parity.sh`, dumps every case in dark and checks each element: the
same place and words as in light, and enough contrast with what is under it.

`cpp-tutor-app --drive <dir>` is the app for a user who only sees pictures:
`scripts/student.py` opens it, clicks, presses keys and scrolls, and saves the
window after each action, with what was expected of it in `<dir>/log.jsonl`.

The screenshot command accepts a fixture name or source path. Steps start at
one. Use `--view calls|log|graph` to capture the Call Tree (tree or log) or
Graph tab instead of Memory, `--legend` to open the legend, `--window WxH`
for the size, `--break <line>` for a breakpoint, `--hover <line>:<col>` for a
value in the code, `--stdin <text>` for the program's input and `--no-run` for the start screen; `shapes`, `heap` and `dp` are accepted and show
Memory, where those views now live. The review script saves seventeen PNGs under
`~/.cache/cpp-tutor/shots`. The benchmark replays every visible step of six
fixtures after recording each in a warm container with cache reuse disabled.
Default window size is 1280×800 points. The large window is 1440×900 points.
`--bench` also prints a `STAGES` line per fixture (`indexed_ms`,
`first_paint_ms`). `--bench --record-ahead [--record-ahead-delay ms]` types
each fixture with a unique comment, so every run is a cache miss, idles 1 s,
then presses Visualize. Its `first_paint_ms` is the time from Visualize to
step 1 when the user paused first.
The grid benchmark changes 10,000 visible digits per frame. It tests the
renderer separately from the normal memory layout.

Timings end at the last wgpu paint callback. They include waiting for a
render target and exclude display scanout. The prepare time is measured
before the render target is acquired. Launch starts at entry to main.
Memory is a resident size sample after each replay. Benchmarks use default
settings and leave the user's preferences unchanged.

## Windows and Linux

`runner/src/platform.rs` holds what differs between systems: folders, how
Docker is found and how it is given a shared folder. Keys are in
`app/src/keymap.rs`.
`--window-menus` puts the menus inside the window on a Mac too, to look at
them there. The programs still run in Docker, on the chip of the computer.

- `scripts/package-windows.sh [x64|arm64]` makes the installer and the zip in
  Git Bash on Windows, with Inno Setup 6.
- `scripts/package-linux.sh` makes the `.deb` and the AppImage for the chip it
  runs on. The oldest Linux they run on is the one they were made on.
- `scripts/try-app.py <app> <folder> [image|none]` uses an app as a person
  would and keeps a picture of every step.
- `scripts/compare-chips.py` compares what x64 and arm64 recordings show.

`.github/workflows/platforms.yml` runs the tests on x64 and ARM machines of
both systems, records with real Docker on Linux of both chips and on Windows
x64 (Docker inside WSL 2, reached through `.github/scripts/docker-shim.rs`),
installs each package on a clean machine and uses it. The pictures are in the
`try-*` artifacts. GitHub's Windows ARM machines can't run WSL 2, so recording
is not tested there.

## Releasing

Bump the version in `crates/app/Cargo.toml` and `Cargo.lock`, say what is new in
`.github/release-notes.md`, push `main`, then run:

```bash
scripts/release.sh
```

It runs the offline tests, pushes the tag, waits for GitHub to build the
recorder image for both chips and the Windows and Linux packages, packages the
Mac app on this Mac and uploads a draft with all of them and their checksums.
Test the draft before publishing it. After a failure, run it again: it goes on
from the tag. It needs `gh`, signed in, and about 700 MB of disk until it ends.

To have GitHub package the Mac app instead, push the tag and run
`gh workflow run release.yml --ref v<version>`.
