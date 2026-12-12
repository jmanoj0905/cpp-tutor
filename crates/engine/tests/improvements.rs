//! The visual gate's `IMPROVEMENT` rows, pinned.
//!
//! An `IMPROVEMENT` passes the gate without the user's approval (it fills a
//! placeholder, `?` or missing value and changes nothing else on its step),
//! so each one is listed in [`PINNED`] by `(case, old row)`: a new one, or
//! one that goes away, fails this test until the list is updated on
//! purpose. Tasks 9–11 each run their gate scope here.
//!
//! Needs the recorder image and the goldens in `$HOME/.cache/cpp-tutor`
//! (see `cpp-tutor gate`), so it runs only with `CPP_TUTOR_GATE=1`:
//!
//!   CPP_TUTOR_GATE=1 cargo test -p engine --test improvements

use cpp_tutor_cli::gate::{run_outcomes, Options};
use std::path::PathBuf;

/// Every IMPROVEMENT row in the scopes below: `<case> memory <old row>`
/// for a memory improvement, `<case> step <what>` for a step one (a
/// `__return__` the old trace lacked). Task 9's scope has none.
const PINNED: &[&str] = &[];

fn enabled() -> bool {
    std::env::var("CPP_TUTOR_GATE").as_deref() == Ok("1")
}

fn improvements(groups: &[&str], only: &[&str]) -> Vec<String> {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opts = Options {
        groups: groups.iter().map(|s| s.to_string()).collect(),
        only: only.iter().map(|s| s.to_string()).collect(),
        steps_only: false,
        dump: false,
        jobs: 4,
    };
    let mut out = Vec::new();
    for o in run_outcomes(&repo, &opts).expect("gate") {
        let key = o.case.key();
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
fn task_9_scope_improvements_are_pinned() {
    if !enabled() {
        eprintln!("skipped: set CPP_TUTOR_GATE=1");
        return;
    }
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
