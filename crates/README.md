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
