//! The visual gate's `IMPROVEMENT` rows, pinned.
//!
//! An `IMPROVEMENT` passes the gate without the user's approval (it fills a
//! placeholder, `?` or missing value and changes nothing else on its step),
//! so each one is listed in [`PINNED`] by `(case, old row)`: a new one, or
//! one that goes away, fails this test until the list is updated on
//! purpose. Tasks 9–11 each run their gate scope here, with its own list.
//!
//! Needs the recorder image and the goldens in `$HOME/.cache/cpp-tutor`
//! (see `cpp-tutor gate`), so every test is `#[ignore]`d and runs only as
//! (see `crates/README.md`):
//!
//!   CPP_TUTOR_GATE=1 cargo test -p cpp-tutor-cli --test improvements -- --ignored

use cpp_tutor_cli::gate::{count_table, run_outcomes, Options, Verdict};
use std::path::PathBuf;

/// Every IMPROVEMENT row in each scope below: `<case> memory <old row>`
/// for a memory improvement, `<case> step <what>` for a step one (a
/// `__return__` the old trace lacked). Task 9's scope has none.
const PINNED: &[&str] = &[];

/// Task 10's scope (node containers, graph, the two `unordered_map` dp
/// cases). `stl__tree`'s last row is main's `return`, read by the old
/// printer at a stale frame pointer (its memory is class V2d): the old
/// step has no return value and the engine's has main's, 12.
const PINNED_T10: &[&str] =
    &[r#"stl__tree step old 8 new 7: 9 return [main] | returns [] -> [(0, "12")]"#];

fn require_gate() {
    assert_eq!(
        std::env::var("CPP_TUTOR_GATE").as_deref(),
        Ok("1"),
        "set CPP_TUTOR_GATE=1 to run the gate tests"
    );
}

fn improvements(groups: &[&str], only: &[&str]) -> Vec<String> {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opts = Options {
        groups: groups.iter().map(|s| s.to_string()).collect(),
        only: only.iter().map(|s| s.to_string()).collect(),
        steps_only: false,
        analyses: Vec::new(),
        dump: false,
        jobs: 4,
    };
    let mut out = Vec::new();
    for o in run_outcomes(&repo, &opts).expect("gate") {
        let key = o.case.key();
        // A FAIL or DIFF case has no improvements to list, so it would pass
        // an empty pin list vacuously.
        assert!(
            !matches!(o.result.verdict, Verdict::Fail | Verdict::Diff),
            "{key}: {:?} {}",
            o.result.verdict,
            o.result.note
        );
        for (a, _) in &o.result.improvements {
            out.push(format!("{key} memory {a}"));
        }
        for what in &o.result.steps.improvements {
            out.push(format!("{key} step {what}"));
        }
    }
    out.sort();
    out
}

#[test]
#[ignore = "needs CPP_TUTOR_GATE=1, the recorder images and the goldens"]
fn task_9_scope_improvements_are_pinned() {
    require_gate();
    let got = improvements(
        &["stl", "dp", "cpp17", "recursion"],
        &[
            "vector-bool",
            "vector-of-strings",
            "vector-vector-bool",
            "sso-string",
            "string-array",
            "deque",
            "adaptor",
            "empty-queue",
            "matrix",
            "structlike",
            "subsets",
            "subsets-vec",
        ],
    );
    assert_eq!(got, PINNED, "IMPROVEMENT rows changed: pin or explain them");
}

#[test]
#[ignore = "needs CPP_TUTOR_GATE=1, the recorder images and the goldens"]
fn task_10_scope_improvements_are_pinned() {
    require_gate();
    let mut got = improvements(
        &["stl", "graph"],
        &["list", "node-containers", "tree", "hash"],
    );
    // `--only` filters the stl group; graph runs whole (as `cpp-tutor gate`).
    got.extend(improvements(&["dp"], &["map-counter", "map-memo"]));
    got.sort();
    assert_eq!(
        got, PINNED_T10,
        "IMPROVEMENT rows changed: pin or explain them"
    );
}

/// Every IMPROVEMENT in the full gate (every fixture and every extra,
/// `spin` and `long_run` included). Task 11's own scope (iterator,
/// smartptr, sharedptr) has none, so the full list is Task 10's one row:
/// any new IMPROVEMENT anywhere fails here until it is pinned.
const PINNED_FULL: &[&str] = PINNED_T10;

#[test]
#[ignore = "needs CPP_TUTOR_GATE=1, the recorder images and the goldens"]
fn task_11_scope_has_no_improvements() {
    require_gate();
    let got = improvements(&["stl"], &["iterator", "smartptr", "sharedptr"]);
    assert_eq!(got, PINNED, "IMPROVEMENT rows changed: pin or explain them");
}

#[test]
#[ignore = "needs CPP_TUTOR_GATE=1, the recorder images and the goldens"]
fn full_gate_improvements_are_exactly_the_pinned_set() {
    require_gate();
    let got = improvements(&[], &[]);
    assert_eq!(
        got, PINNED_FULL,
        "IMPROVEMENT rows changed: pin or explain them"
    );
}

/// The full gate's per-case class counts, pinned: any drift (a class that
/// starts or stops firing, a row count that moves, a new case) fails until
/// `tests/data/gate-counts.txt` is updated on purpose. A full
/// `cpp-tutor gate` writes the current table to
/// `$HOME/.cache/cpp-tutor/gate-counts.txt`; diff it against the pinned one.
#[test]
#[ignore = "needs CPP_TUTOR_GATE=1, the recorder images and the goldens"]
fn full_gate_class_counts_are_pinned() {
    require_gate();
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opts = Options {
        groups: Vec::new(),
        only: Vec::new(),
        steps_only: false,
        analyses: Vec::new(),
        dump: false,
        jobs: 4,
    };
    let got = count_table(&run_outcomes(&repo, &opts).expect("gate"));
    let pinned_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/gate-counts.txt");
    let pinned = std::fs::read_to_string(&pinned_path).expect("pinned gate counts");
    if got != pinned {
        let actual = std::env::temp_dir().join("gate-counts.actual.txt");
        let _ = std::fs::write(&actual, &got);
        let changed: Vec<String> = got
            .lines()
            .filter(|l| !pinned.lines().any(|p| p == *l))
            .map(|l| format!("+ {l}"))
            .chain(
                pinned
                    .lines()
                    .filter(|p| !got.lines().any(|l| l == *p))
                    .map(|l| format!("- {l}")),
            )
            .collect();
        panic!(
            "gate class counts drifted (actual table in {}): explain, then re-pin\n{}",
            actual.display(),
            changed.join("\n")
        );
    }
}
