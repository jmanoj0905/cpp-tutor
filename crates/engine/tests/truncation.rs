//! A log cut by the watchdog, through the whole step pipeline: a committed
//! recording (`tests/data/loops_returns`) cut mid-record and exactly on a
//! record boundary. Neither panics, and both are labelled as the old
//! `--trace-truncated` path labelled a killed run: too long.

use engine::decode::Inputs;
use engine::frames::CallSites;
use engine::program::Program;
use engine::steps::{build_model_steps, log_cut, Label, StepSequence, DISPLAY_CAP};
use engine::Trace;
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::PathBuf;

fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{file}.gz"));
    let gz = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    GzDecoder::new(&gz[..]).read_to_end(&mut out).unwrap();
    out
}

fn source() -> String {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/equivalence/loops_returns.cpp");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// (visible rows as (raw, line, event), label) of `exe` + `log`.
type Summary = (Vec<(u32, i32, &'static str)>, Option<Label>);

fn steps(exe: &[u8], log: &[u8], src: &str) -> Summary {
    let prog = Program::load(exe, log).unwrap();
    let trace = prog.trace(log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let s: StepSequence = build_model_steps(inp, src, None, DISPLAY_CAP);
    let rows = (0..s.rows.len())
        .map(|i| (s.rows[i].raw, s.rows[i].line, s.event_name(i)))
        .collect();
    (rows, s.label)
}

#[test]
fn a_cut_log_is_labelled_too_long() {
    let (exe, log) = (data("loops_returns.exe"), data("loops_returns.tlog"));
    let src = &source();
    let full = Trace::index(&log).unwrap();
    assert_eq!(full.exit_code(), Some(0));
    assert!(!log_cut(&full));
    let (full_rows, label) = steps(&exe, &log, src);
    assert_eq!(label, None);
    assert_eq!(full_rows.last().unwrap().2, "return");

    // On a boundary: the first prefix past the middle that parses cleanly,
    // with no END (a watchdog kill between two records). Mid-record: one
    // byte more, a lone tag.
    let boundary = (log.len() / 2..log.len() - 2)
        .find(|&n| !Trace::index(&log[..n]).unwrap().truncated())
        .expect("a record boundary");
    let mid = boundary + 1;
    for (what, n) in [("mid-record", mid), ("boundary", boundary)] {
        let cut = &log[..n];
        let t = Trace::index(cut).unwrap();
        assert_eq!(t.truncated(), what == "mid-record", "{what}");
        assert_eq!(t.exit_code(), None, "{what}");
        assert!(!t.max_steps_exceeded(), "{what}");
        assert!(log_cut(&t), "{what}");
        let (rows, label) = steps(&exe, cut, src);
        assert_eq!(label, Some(Label::TooLong), "{what}");
        assert!(!rows.is_empty(), "{what}");
        assert!(rows.len() <= full_rows.len(), "{what}");
        // The last row is labelled; it is never the faux `return`.
        assert_eq!(
            rows.last().unwrap().2,
            "instruction_limit_reached",
            "{what}"
        );
    }
    // A cut exactly before END (every step delivered) is still a cut.
    let no_end = &log[..log.len() - 2];
    let t = Trace::index(no_end).unwrap();
    assert!(!t.truncated() && t.exit_code().is_none() && log_cut(&t));
    assert_eq!(steps(&exe, no_end, src).1, Some(Label::TooLong));
}
