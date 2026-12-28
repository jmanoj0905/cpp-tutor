//! What an amd64 recording has that the arm64 ones of the other tests do not.
mod common;
use common::{step_on, Shown};
use engine::{steps::Event, Session};

fn recorded() -> Session {
    common::session("amd64", include_str!("data/amd64.cpp"))
}

/// `char` is signed there: it still is a letter, and `signed char` a number.
#[test]
fn a_signed_char_is_a_letter() {
    let m = Shown::at(&recorded(), "qsort(a, 6");
    assert_eq!(m.text("word"), "\"abc\"");
    assert_eq!(m.text("letter"), "'x'");
    assert_eq!(m.text("low"), "-56");
    assert_eq!(m.text("accent"), "\"\u{c3}\u{a9}\"");
}

/// The code after `return -1;` begins with instructions that GCC gives no
/// line, which a debugger reads as that of the `return`.
#[test]
fn a_line_that_never_ran_is_no_step() {
    let s = recorded();
    let line = |marker: &str| {
        let at = s.source().lines().position(|l| l.contains(marker));
        at.unwrap() as i32 + 1
    };
    let (skipped, first) = (line("return -1;"), line("v.empty()"));
    assert!((0..s.rows()).all(|i| s.row(i).line != skipped));
    let i = step_on(&s, "v.empty()");
    assert_eq!(s.row(i).line, first);
    assert_eq!(s.row(i + 1).line, line("copy(v.size()"));
}

/// The frame goes in several pops: its variables are still there at the end,
/// also those far below where the stack then ends.
#[test]
fn a_returning_function_still_shows_its_variables() {
    let s = recorded();
    let i = (0..s.rows())
        .find(|&i| {
            let r = s.row(i);
            r.event == Event::Return && r.frames.last().unwrap().name.starts_with("largest")
        })
        .unwrap();
    let m = Shown::step(&s, i);
    assert_eq!(m.text("big.[0]"), "7");
    assert!(m.text("v").starts_with("-> 0x"), "{}", m.text("v"));
}

/// `qsort` calls `cmp`, all on one line, again and again.
#[test]
fn calls_from_library_code_are_counted() {
    let s = recorded();
    let calls = s.call_tree().nodes.iter();
    let n = calls.filter(|n| n.func_name == "cmp").count();
    let m = Shown::step(&s, s.rows() - 1);
    let globals = &m.0.globals;
    let shown = globals.indices().map(|i| m.0.cells.cell(i as u32));
    let ran = shown
        .filter(|c| m.0.cells.get(c.name) == "calls")
        .map(|c| m.0.cells.get(c.display_value).to_owned())
        .next();
    assert_eq!(ran, Some(n.to_string()));
}
