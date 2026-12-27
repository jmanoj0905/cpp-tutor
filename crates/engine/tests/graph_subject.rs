//! What the Graph tab shows: one subject for the whole run.
mod common;
use common::step_on;
use engine::analysis::graph::{graph_at, GraphKind, GraphScene};
use engine::Session;

macro_rules! open {
    ($name:literal) => {
        common::session($name, include_str!(concat!("data/", $name, ".cpp")))
    };
}
/// The kinds shown, in order, without repeats.
fn kinds(s: &Session) -> Vec<GraphKind> {
    let mut v: Vec<_> = (0..s.rows())
        .filter_map(|i| graph_at(s, i))
        .map(|g| g.kind)
        .collect();
    v.dedup();
    v
}
fn labels(g: &GraphScene) -> String {
    let v: Vec<_> = g.nodes.iter().map(|n| n.label.as_str()).collect();
    v.join(" ")
}
fn on_path(g: &GraphScene) -> Vec<(&str, &str)> {
    let on = g.edges.iter().filter(|e| e.on_path);
    on.map(|e| (e.from.as_str(), e.to.as_str())).collect()
}

#[test]
fn a_square_grid_stays_that_grid() {
    let s = open!("subject_grid");
    assert_eq!(kinds(&s), [GraphKind::Grid]);
    let g = graph_at(&s, step_on(&s, "// done")).unwrap();
    // Not `visited`, `dist` or `res`, which are as large.
    assert_eq!(labels(&g), "0 0 1 0 1 1 1 1 1");
}

#[test]
fn the_cell_being_worked_on_is_marked() {
    let s = open!("subject_grid");
    let g = graph_at(&s, step_on(&s, "// start")).unwrap();
    assert_eq!(g.overlays.current, ["0,0"]);
    // `dist[nr][nc]`, not where the first loops ended.
    let g = graph_at(&s, step_on(&s, "// reached")).unwrap();
    assert_eq!(g.overlays.current, ["0,2"]);
}

#[test]
fn a_sort_shows_degrees_what_is_done_and_the_edge_it_follows() {
    let s = open!("subject_topo");
    assert_eq!(kinds(&s), [GraphKind::Adjlist]);
    let g = graph_at(&s, step_on(&s, "// edges only")).unwrap();
    assert_eq!(g.edges.len(), 4);
    let line = s.row(step_on(&s, "// relax")).line;
    // The second edge followed: 0 is done.
    let at = (0..s.rows())
        .filter(|&i| s.row(i).line == line)
        .nth(1)
        .unwrap();
    let g = graph_at(&s, at).unwrap();
    assert_eq!(g.dist_name.as_deref(), Some("indegree"));
    let degrees: Vec<_> = g.dist.iter().map(|d| d.1.as_str()).collect();
    assert_eq!(degrees, ["0", "0", "1", "2"]);
    assert_eq!(g.overlays.visited, ["0"]);
    assert_eq!(on_path(&g), [("0", "2")]);
    assert_eq!(g.overlays.current, ["0", "2"]);
}

#[test]
fn objects_with_neighbours_are_a_graph() {
    let s = open!("subject_objects");
    let g = graph_at(&s, step_on(&s, "// linked")).unwrap();
    assert_eq!(g.kind, GraphKind::Adjlist);
    assert_eq!(labels(&g), "1 2 3");
    // `a` and `b` know each other; `c` knows nobody.
    let directed: Vec<_> = g.edges.iter().map(|e| e.directed).collect();
    assert_eq!(directed.iter().filter(|d| **d).count(), 1);
    assert_eq!(directed.len(), 2);
    let names: Vec<_> = g.overlays.fingers.iter().map(|f| f.1.join(" ")).collect();
    assert_eq!(names, ["a", "b at", "c"]);
}

#[test]
fn an_array_walked_as_a_heap_is_a_tree() {
    let s = open!("subject_heap");
    assert_eq!(kinds(&s), [GraphKind::Tree]);
    let g = graph_at(&s, step_on(&s, "// heap ready")).unwrap();
    assert_eq!(labels(&g), "9 7 4 1 3");
    let g = graph_at(&s, step_on(&s, "// swap")).unwrap();
    assert!(g.overlays.current.contains(&"0".to_owned()));
}
