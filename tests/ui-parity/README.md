# UI parity cases

`cases.json` lists the cases `cpp-tutor-app --dump-scene <id>` renders, and
`reference/<id>.json` what each of them looked like when it was last
accepted. `scripts/ui-parity.sh` dumps them all and compares them with
`cpp-tutor ui-diff`; `scripts/ui-parity.sh --accept` makes the current ones
the reference. Look at the screenshots in
`~/.cache/cpp-tutor/ui-parity/desktop/` before accepting, and commit the
reference with the change that caused it.

Up to 0.1.0 the reference was the web site. 0.2.0 redesigned every screen in
these cases, so the app is now its own reference. `behaviour.md` is the
interaction inventory.

A case is:

- `id`: `<group>-<name>[-<state>]`, plus `@1280` for the 1280×800 window.
  Every case exists at both 1440×900 and 1280×800.
- `fixture`: a `tests/fixtures` path without extension.
- `at`: the execution point `{line, event, occurrence}` (or `null` for a
  compile error), sought before the state actions.
- `window`, `fontSize` (always `M`).
- `state`: actions applied in order, each exactly one of:
  - `{"key": "Mod+K"}`: a key chord (`Mod`, `Shift`, `Alt`, `Ctrl`, named
    keys such as `Escape`, `Home`, `?`, `t`).
  - `{"click": "<node id>"}`: a click on the centre of the node with that id
    in the current scene. An id the scene does not have fails the case.
  - `{"drag": {"id": "<node id>", "dx": -360, "dy": 0}}`: press on the
    node's centre, move by (dx, dy) points in ten steps, release. Used to
    narrow the split by dragging `divider`.

After the actions the pointer is parked at (0, 0) and the scene is taken
once it is stable. A desktop dump whose state cannot be reached yet (a
click on an id it does not draw) fails loudly; `ui-parity.sh` lists it and
`ui-diff` reports the case as present in the reference only.

`allowed.json` can classify differences without accepting them. It is empty:
accept a meant change instead. Each entry names a `case` (or
`*`), a `kind`, a `reason`, the `test` that pins it, and an `id`: exact,
`prefix/**` for a node and its subtree, or `name[*]` for every index of one
family (`vcr.mark[*]`). An entry that matches nothing is stale, and one
that covers more than 20 nodes of a case is too broad; both fail the run.
An entry may instead declare `count: N` (R26): the exact number of diffs it
must classify in its case, checked in place of the 20-node cap, so it fails
on fewer, more or none. A paired Geometry and Missing entry over one family
therefore pins the desktop's own count (reference 8 marks, desktop 7: Geometry 6
for the marks that moved, Missing 1), not the union of the two sides. Use
it only for nodes whose number is derived from something pinned elsewhere,
such as `vcr.mark[*]` (one mark per step up to 60, with step counts pinned
by `crates/cli/tests/data/gate-counts.txt`), and give such entries a single
case each: ui-diff rejects a `count` entry whose case is `*` or whose id is
not a `name[*]` family. Under `--only`, a counted entry outside the
prefixes is skipped, like the stale check.

A `Text` entry may declare `digits: true`: it then takes a diff only when
the two texts are equal after each run of digits is replaced by `#`
("Step 8 of 9" against "Step 9 of 10" passes, "Step 8 / 9" does not). Use
it for step numbers that differ only because the traces differ in length;
ui-diff rejects it on any other kind.

Every entry's `test` names one or more `file › fn` pins separated by `; `.
`crates/cli/tests/ui_diff.rs › allowlist_tests_exist` fails if a file or
function is missing. A pin that runs only with `--include-ignored` (Docker
or the gate) is called gated in the entry's reason.

A scene with two nodes of one id is an error naming the case and id: the
diff pairs nodes by id.
