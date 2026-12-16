# UI parity cases

`cases.json` lists the cases both sides render: `scripts/ui-reference.sh`
captures the site (`scripts/ui-parity/capture.cjs` + `web-map.js`), and
`cpp-tutor-app --dump-scene <id>` the desktop. `scripts/ui-parity.sh` runs
both and `cpp-tutor ui-diff`. `behaviour.md` is the interaction inventory.

A case is:

- `id`: `<group>-<name>[-<state>]`, plus `@1280` for the 1280×800 window.
  Every case exists at both 1440×900 and 1280×800.
- `fixture`: a `tests/fixtures` path without extension.
- `at`: the execution point `{line, event, occurrence}` (or `null` for a
  compile error). Each side seeks it before the state actions.
- `window`, `fontSize` (always `M`: the site never applies its font-size
  setting, see `behaviour.md`).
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
`ui-diff` reports the case as present on the web side only.

`allowed.json` classifies known differences. Each entry names a `case` (or
`*`), a `kind`, a `reason`, the `test` that pins it, and an `id`: exact,
`prefix/**` for a node and its subtree, or `name[*]` for every index of one
family (`vcr.mark[*]`). An entry that matches nothing is stale, and one
that covers more than 20 nodes of a case is too broad; both fail the run.
An entry may instead declare `count: N` (R26): the exact number of nodes it
must match in every case it applies to, checked in place of the 20-node cap,
so it fails on fewer, more or none. Use it only for nodes whose number is
derived from something pinned elsewhere, such as `vcr.mark[*]` (one mark per
step up to 60, with step counts pinned by `crates/cli/tests/data/gate-counts.txt`),
and give such entries a single case each: ui-diff rejects a `count` entry
whose case is `*` or whose id is not a `name[*]` family. Under `--only`, a
counted entry outside the prefixes is skipped, like the stale check.
