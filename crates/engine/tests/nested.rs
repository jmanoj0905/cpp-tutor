//! What the memory view shows for containers inside containers. The old
//! site's rules (`stl_contiguous.rs`, `stl_nodes.rs`) still hold for the
//! models the gates compare.
mod common;
use common::Shown;

fn shown() -> Shown {
    let s = common::session("nested", include_str!("data/nested.cpp"));
    Shown::at(&s, "puts(\"CHECK\")")
}

#[test]
fn a_pair_shows_its_own_two_values() {
    let m = shown();
    assert_eq!(m.text("front"), "((4, 5), 6)");
    assert_eq!(m.text("front.first.first"), "4");
    assert_eq!(m.text("front.first.second"), "5");
    assert_eq!(m.text("front.second"), "6");
    assert_eq!(m.text("back"), "(7, (8, 9))");
    assert_eq!(m.text("edge.second"), "3");
    assert_eq!(m.text("memo.[0]"), "((1, 2), 3)");
    assert_eq!(m.text("memo.[0].value"), "3");
    assert_eq!(m.text("states.[0]"), "(1, (2, 3))");
}

#[test]
fn the_outer_type_says_what_a_container_is() {
    let m = shown();
    assert_eq!(m.kind("groups"), "vector");
    assert_eq!(m.kind("groups.[0]"), "set");
    assert_eq!(m.text("groups.[0].[0]"), "5");
    assert_eq!(m.kind("chains"), "vector");
    assert_eq!(m.text("chains.[0].[0]"), "1");
    assert_eq!(m.text("tables.[0].[0]"), "(1, 2)");
    assert_eq!(m.kind("tagged"), "pair");
    assert_eq!(m.text("tagged.second.[0]"), "2");
    assert_eq!(m.kind("box"), "");
    assert_eq!(m.text("box.v"), "\"boxed\"");
}

#[test]
fn a_map_keeps_its_keys_and_every_value() {
    let m = shown();
    assert_eq!(m.text("words.[0].key"), "\"key\"");
    assert_eq!(m.text("words.[0].value.[0]"), "\"one\"");
    assert_eq!(m.text("words.[0].value.[1]"), "\"two\"");
    assert_eq!(m.text("tags.[0].key"), "\"a\"");
    assert_eq!(m.text("tags.[0].value.[0]"), "\"z\"");
    assert_eq!(m.text("grid.[0].value.[0]"), "(2, 3)");
    assert_eq!(m.text("times.[0].key"), "\"alice\"");
    assert_eq!(m.text("times.[0].value.[0]"), "(1, \"happy\")");
}

#[test]
fn deep_nesting_shows_values_and_no_library_parts() {
    let m = shown();
    assert_eq!(m.text("cube.[1].[1].[0]"), "-1");
    assert_eq!(m.text("adj.[0].[0]"), "(1, 5)");
    assert_eq!(m.text("rows.[0].[0]"), "\"ab\"");
    assert_eq!(
        m.text("rows.[0].[1]"),
        "\"a string too long to be kept inside\""
    );
    assert_eq!(m.library_parts(), Vec::<String>::new());
}

#[test]
fn a_variable_named_like_a_library_member_is_still_itself() {
    let m = shown();
    assert_eq!(m.kind("c"), "stack");
    assert_eq!(m.text("c.[0]"), "8");
}

#[test]
fn small_library_types_show_what_they_hold() {
    let m = shown();
    assert_eq!(m.kind("owned"), "unique_ptr");
    assert_eq!(m.text("some"), "4");
    assert_eq!(m.text("none"), "nullopt");
    assert_eq!(m.text("either"), "\"text\"");
    assert_eq!(m.text("view"), "\"view\"");
    assert_eq!(m.text("twice"), "a function");
    assert_eq!(m.text("lock"), "unlocked");
    assert_eq!(m.kind("it"), "iterator");
    assert_eq!(m.text("add"), "lambda");
    assert_eq!(m.text("add.k"), "3");
}

#[test]
fn labels_spell_types_as_the_program_does() {
    let m = shown();
    assert_eq!(m.text("words"), "map<string, vector<string>> · 1");
    assert_eq!(m.text("cube"), "vector<vector<vector<int>>> · 2");
    assert_eq!(m.text("adj.[0]"), "vector<pair<int, int>> · 1");
    assert_eq!(m.text("states"), "queue<pair<int, pair<int, int>>> · 1");
}
