//! What a loop's variables show from one round to the next.
mod common;
use common::Shown;
use engine::analysis::{graph::graph_as, indices::marks_at};

const UNSET: &str = "<UNINITIALIZED>";

fn session() -> engine::Session {
    common::session("loops", include_str!("data/loops.cpp"))
}
/// The steps on the line of `marker`.
fn steps(s: &engine::Session, marker: &str) -> Vec<usize> {
    let line = s.row(common::step_on(s, marker)).line;
    (0..s.rows()).filter(|&i| s.row(i).line == line).collect()
}

/// The stack still holds what the round before left there.
#[test]
fn a_variable_declared_again_waits_for_its_line_again() {
    let s = session();
    for i in steps(&s, "int late") {
        assert_eq!(Shown::step(&s, i).text("late"), UNSET);
    }
    let shown: Vec<_> = steps(&s, "int at = 0")
        .into_iter()
        .map(|i| Shown::step(&s, i).text("at").to_owned())
        .collect();
    assert_eq!(shown, [UNSET, "0", "1", UNSET, "0", "1"]);
    let inside: Vec<_> = steps(&s, "puts(\"AT\")")
        .into_iter()
        .map(|i| Shown::step(&s, i).text("at").to_owned())
        .collect();
    assert_eq!(inside, ["0", "1", "0", "1"]);
    let each: Vec<_> = steps(&s, "for (auto i : a)")
        .into_iter()
        .map(|i| Shown::step(&s, i))
        .map(|m| m.find("i").map(|_| m.text("i").to_owned()))
        .collect();
    let shown = [Some(UNSET), Some("1"), Some("2"), Some("0")];
    assert_eq!(each, shown.map(|v| v.map(str::to_owned)));
}

/// The room for marks stays when their loop is over: the array must not move.
#[test]
fn an_array_keeps_its_room_for_marks_after_the_loop() {
    let s = session();
    let i = common::step_on(&s, "puts(\"VALUE\")");
    let m = Shown::step(&s, i).0;
    let all = marks_at(&s, i, &m);
    assert!(!all.is_empty());
    assert!(all.iter().all(|m| m.first.is_empty() && m.cell.is_none()));
}

/// `for (auto i : a)`: this `i` is an element, not the index of the loop
/// before.
#[test]
fn an_element_of_a_name_that_was_an_index_points_nowhere() {
    let s = session();
    let marks = |marker: &str| -> Vec<(String, usize)> {
        let i = common::step_on(&s, marker);
        let m = Shown::step(&s, i).0;
        let all = marks_at(&s, i, &m);
        all.into_iter().flat_map(|m| m.first).collect()
    };
    assert_eq!(marks("puts(\"INDEX\")"), [("i".to_owned(), 1)]);
    assert_eq!(marks("puts(\"VALUE\")"), []);
}

/// `auto` and `grid` are one picture of a board.
#[test]
fn a_grid_is_the_same_picture_however_it_was_asked_for() {
    let s = session();
    let i = common::step_on(&s, "puts(\"NEAR\")");
    let at = |mode| graph_as(&s, i, mode).unwrap().overlays.current;
    assert_eq!(at("auto"), at("grid"));
}

#[test]
fn an_array_of_containers_has_a_short_type() {
    let mut t = String::new();
    let long = "std::vector<std::__cxx11::basic_string<char, std::char_traits<char>, std::allocator<char> >, std::allocator<std::__cxx11::basic_string<char, std::char_traits<char>, std::allocator<char> > > >[15]";
    let pretty = engine::decode::stl::pretty_type(long);
    engine::decode::stl::write_short_type(&mut t, &pretty);
    assert_eq!(t, "vector<string>[15]");
}
