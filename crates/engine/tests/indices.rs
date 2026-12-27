//! Which elements the running function's variables point at.
mod common;
use common::{step_on, Shown};
use engine::analysis::indices::{marks_at, Marks};
use engine::Session;

fn session() -> Session {
    common::session("indices", include_str!("data/indices.cpp"))
}
/// `name: l@0 r@4 / i@1 [1,2]` for each array, at the `n`-th step on the line.
fn marks(s: &Session, marker: &str, n: usize) -> Vec<String> {
    let line = s.row(step_on(s, marker)).line;
    let step = (0..s.rows())
        .filter(|&i| s.row(i).line == line)
        .nth(n)
        .unwrap();
    let m = Shown::step(s, step).0;
    let list = |v: &[(String, usize)]| {
        let v: Vec<_> = v.iter().map(|(n, i)| format!("{n}@{i}")).collect();
        v.join(" ")
    };
    let show = |x: &Marks| {
        let name = m.cells.get(m.cells.cell(x.array).name);
        let mut t = format!("{name}: {}", list(&x.first));
        if !x.second.is_empty() {
            t += &format!(" / {}", list(&x.second))
        }
        if let Some(c) = x.cell {
            t += &format!(" {c:?}")
        }
        t
    };
    marks_at(s, step, &m).iter().map(show).collect()
}

#[test]
fn a_search_marks_the_callers_array() {
    let s = session();
    assert_eq!(marks(&s, "// search", 0), ["nums: l@0 r@4 mid@2"]);
    assert_eq!(marks(&s, "// search", 1), ["nums: l@3 r@4 mid@3"]);
}

#[test]
fn a_pointer_into_an_array_counts_from_there() {
    let s = session();
    // `a` is `raw + 1`.
    assert_eq!(marks(&s, "// swap", 0), ["raw: j@2"]);
}

#[test]
fn a_table_marks_its_row_column_and_cell() {
    let s = session();
    // i = 1, j = 2: "a" and "cab".
    assert_eq!(
        marks(&s, "// match", 1),
        ["a: i-1@0", "b: j-1@1", "dp: i@1 / j@2 (1, 2)", "[1]: j@2"]
    );
}

#[test]
fn a_member_is_marked_too() {
    let s = session();
    assert_eq!(marks(&s, "// pushed", 1), ["items: at@1"]);
}

#[test]
fn a_caller_marks_nothing_while_another_runs() {
    let s = session();
    // `n` is no index of `raw`, whose only use has a number.
    assert!(marks(&s, "return at + n", 0).is_empty());
}
