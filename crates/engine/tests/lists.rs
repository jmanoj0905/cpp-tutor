//! Lists that point more than one way, and lists that are turned around.
mod common;
use common::step_on;
use engine::analysis::shapes::{shapes_at, Role, ShapeKind, ShapeModel};
use engine::Session;

fn session() -> Session {
    common::session("lists", include_str!("data/lists.cpp"))
}
fn shape(s: &Session, step: usize, name: &str) -> ShapeModel {
    shapes_at(s, step)
        .into_iter()
        .find(|x| x.type_name == name)
        .unwrap_or_else(|| panic!("no {name} at {step}"))
}
fn label(m: &ShapeModel, id: &str) -> String {
    m.nodes.iter().find(|n| n.id == id).unwrap().label.clone()
}
/// Each row's values, `|` between rows.
fn rows(m: &ShapeModel) -> String {
    let row = |r: &Vec<String>| {
        let values: Vec<_> = r.iter().map(|id| label(m, id)).collect();
        values.join(" ")
    };
    m.groups.iter().map(row).collect::<Vec<_>>().join(" | ")
}
fn edges(m: &ShapeModel, role: Role) -> Vec<String> {
    let mut v: Vec<_> = m
        .edges
        .iter()
        .filter(|e| e.role == role)
        .map(|e| format!("{}{}", label(m, &e.from_id), label(m, &e.to_id)))
        .collect();
    v.sort();
    v
}
/// Every step on the line holding `marker`.
fn all_on(s: &Session, marker: &str) -> Vec<usize> {
    let line = s.row(step_on(s, marker)).line;
    (0..s.rows()).filter(|&i| s.row(i).line == line).collect()
}

#[test]
fn a_doubly_linked_list_is_a_list() {
    let s = session();
    let m = shape(&s, step_on(&s, "both ready"), "Both");
    assert_eq!(m.kind, ShapeKind::List);
    assert_eq!(rows(&m), "1 2 3 4");
    assert_eq!(edges(&m, Role::Next), ["12", "23", "34"]);
    assert_eq!(edges(&m, Role::Prev), ["21", "32", "43"]);
}

#[test]
fn its_nodes_stay_while_it_is_turned_around() {
    let s = session();
    for i in all_on(&s, "both turned") {
        assert_eq!(rows(&shape(&s, i, "Both")), "1 2 3 4", "step {i}");
    }
    let m = shape(&s, step_on(&s, "levels ready"), "Both");
    assert_eq!(rows(&m), "1 2 3 4");
    assert_eq!(edges(&m, Role::Next), ["21", "32", "43"]);
    assert_eq!(edges(&m, Role::Prev), ["12", "23", "34"]);
}

#[test]
fn a_child_is_not_a_next() {
    let s = session();
    let m = shape(&s, step_on(&s, "levels ready"), "Level");
    assert_eq!(m.kind, ShapeKind::List);
    assert_eq!(rows(&m), "1 2 3 | 4 | 5 | 6");
    assert_eq!(edges(&m, Role::Next), ["12", "23"]);
    assert_eq!(edges(&m, Role::Down), ["14", "26", "45"]);
    assert!(m.detached.is_empty(), "{:?}", m.detached);
}

#[test]
fn three_ways_are_a_list_too() {
    let s = session();
    let m = shape(&s, step_on(&s, "ways ready"), "Way");
    assert_eq!(m.kind, ShapeKind::List);
    assert_eq!(edges(&m, Role::Next), ["12"]);
    assert_eq!(edges(&m, Role::Prev), ["21"]);
    assert_eq!(edges(&m, Role::Down), ["13"]);
}

#[test]
fn a_reversed_list_keeps_its_nodes_in_place() {
    let s = session();
    for i in all_on(&s, "item turned") {
        assert_eq!(rows(&shape(&s, i, "Item")), "1 2 3 4", "step {i}");
    }
    let m = shape(&s, step_on(&s, "list turned"), "Item");
    assert_eq!(rows(&m), "1 2 3 4");
    assert_eq!(edges(&m, Role::Next), ["21", "32", "43"]);
}

#[test]
fn a_tree_with_a_thread_stays_a_tree() {
    let s = session();
    let m = shape(&s, step_on(&s, "tree ready"), "Tree");
    assert_eq!(m.kind, ShapeKind::Tree);
}

#[test]
fn a_pointer_to_nothing_is_not_in_a_label() {
    let s = session();
    let m = shape(&s, step_on(&s, "n->prev = a"), "Both");
    assert!(m.nodes.iter().all(|n| !n.label.contains("0x0")));
}

#[test]
fn a_trie_has_its_letters_in_its_nodes() {
    let s = session();
    let m = shape(&s, step_on(&s, "word ready"), "Letter");
    assert_eq!(m.kind, ShapeKind::Trie);
    let nodes: Vec<_> = m
        .nodes
        .iter()
        .map(|n| (n.label.as_str(), n.terminal))
        .collect();
    assert_eq!(nodes, [("", false), ("b", false), ("e", true)]);
}

/// The names say where every pointer is; yellow is for the one at work.
#[test]
fn the_ends_of_a_list_are_not_where_the_program_is() {
    use engine::analysis::graph::graph_at;
    let s = session();
    let at = all_on(&s, "last = at->prev")[1];
    let g = graph_at(&s, at).unwrap();
    let named = |name: &str| {
        let mut f = g.overlays.fingers.iter();
        f.find(|f| f.1.iter().any(|n| n == name))
            .map(|f| f.0.clone())
    };
    let (head, now) = (named("head").unwrap(), named("at").unwrap());
    assert_ne!(head, now);
    assert_eq!(g.overlays.current, [now]);
}
