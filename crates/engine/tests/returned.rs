//! Locals that are returned by value, and locals whose line has not run.
mod common;
use common::{step_on, Shown};
use engine::Session;

const UNSET: &str = "<UNINITIALIZED>";

fn session() -> Session {
    common::session("returned", include_str!("data/returned.cpp"))
}

/// The first step on `marker`'s line with `depth` calls open below `main`.
fn deep(s: &Session, marker: &str, depth: usize) -> usize {
    let line = s.row(step_on(s, marker)).line;
    (0..s.rows())
        .find(|&i| s.row(i).line == line && s.row(i).frames.len() == depth + 1)
        .unwrap()
}

#[test]
fn a_local_that_is_returned_shows_its_values() {
    let s = session();
    let m = Shown::at(&s, "// squares done");
    assert_eq!(m.kind("out"), "vector");
    assert_eq!(m.text("out.[0]"), "2");
    assert_eq!(m.text("out.[2]"), "6");
    let m = Shown::at(&s, "// make done");
    assert_eq!(m.text("made.a"), "2");
    assert_eq!(m.text("made.b"), "2");
}

#[test]
fn it_still_shows_at_the_return_itself() {
    let s = session();
    let end = (0..s.rows())
        .find(|&i| s.row(i).event == engine::steps::Event::Return && s.row(i).frames.len() == 2)
        .unwrap();
    // The first call to return is `twice`, one deeper.
    assert_eq!(&*s.row(end).frames.last().unwrap().name, "squares(int)");
    assert_eq!(Shown::step(&s, end).text("out.[2]"), "6");
}

#[test]
fn a_caller_keeps_its_own_returned_local() {
    let s = session();
    // `make` waits for `squares`, and `rows` for itself.
    let m = Shown::step(&s, deep(&s, "// squares done", 2));
    let made = m.find_in(1, "made.a").unwrap();
    assert_eq!(m.0.cells.get(m.0.cells.cell(made).display_value), "2");
    let m = Shown::step(&s, deep(&s, "// rows done", 3));
    assert_eq!(m.text("all.[0].[0]"), "0");
    for caller in [1, 2] {
        assert!(m.find_in(caller, "all").is_some(), "frame {caller}");
        assert!(m.find_in(caller, "all.[0]").is_none(), "frame {caller}");
    }
}

#[test]
fn a_page_of_the_stack_finds_them_too() {
    let s = session();
    let i = deep(&s, "// rows done", 3);
    let page = Shown(s.memory_page(i, 2..3, &[], &mut Default::default()));
    assert_eq!(page.text("all.[0].[0]"), "0");
    assert!(page.find_in(1, "all").is_some());
}

#[test]
fn the_receiving_variable_waits_for_its_line() {
    let s = session();
    let text = |m: &Shown, name: &str| {
        let i = m.find_in(0, name).unwrap_or_else(|| panic!("no {name}"));
        m.0.cells.get(m.0.cells.cell(i).display_value).to_owned()
    };
    let m = Shown::at(&s, "// squares done");
    assert_eq!(text(&m, "result"), UNSET);
    let m = Shown::at(&s, "// make done");
    assert_eq!(text(&m, "p.a"), UNSET);
    assert_eq!(text(&m, "result.[2]"), "6");
    let m = Shown::at(&s, "// after p");
    assert_eq!(text(&m, "p.a"), "2");
}

#[test]
fn a_local_shows_no_leftovers_before_its_line() {
    let s = session();
    let m = Shown::at(&s, "// before word");
    assert_eq!(m.text("word"), UNSET);
    assert_eq!(m.text("late"), UNSET);
    let m = Shown::at(&s, "// before late");
    assert_eq!(m.text("word"), "\"6!2\"");
    assert_eq!(m.text("late"), UNSET);
    assert_eq!(Shown::at(&s, "// end").text("late.[2]"), "9");
}
