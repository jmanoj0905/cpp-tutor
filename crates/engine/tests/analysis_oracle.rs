//! The whole-trace analyses against their frozen full-decode versions.
#[allow(dead_code)]
#[path = "oracle/corpus.rs"]
mod corpus;
#[path = "oracle/dp.rs"]
mod dp;
#[path = "oracle/graph.rs"]
mod graph;
#[path = "oracle/shapes.rs"]
mod shapes;

use engine::{analysis, Session};

fn compare(name: &str, s: &Session) {
    let (new, old) = (
        analysis::shapes::confirm_shape_types(s),
        shapes::confirm_shape_types(s),
    );
    assert_eq!(new.first_seen, old.first_seen, "{name}");
    assert_eq!(new.self_names, old.self_names, "{name}");
    assert_eq!(new.confirmed, old.confirmed, "{name}");
    let new = analysis::graph::History::build(s).facts();
    assert_eq!(new, graph::facts(s), "{name}");
    let a = s.dp();
    for c in a.tables.keys().filter_map(|id| a.promote(id)) {
        let at = format!("{name} {}", c.cell_id);
        assert_eq!(*a.read_steps(s, &c), dp::collect_read_steps(s, &c), "{at}");
        assert_eq!(*a.cone(s, &c), dp::build_cone(s, &c), "{at}");
        // Every step of a short run, a spread of a long one.
        for step in (0..s.rows()).step_by(s.rows() / 200 + 1) {
            assert_eq!(
                a.dp_view(s, &c, step),
                dp::build_dp_view(s, &c, step),
                "{at} {step}"
            );
        }
    }
}

#[test]
fn analyses_equal_their_oracles() {
    corpus::recordings(compare);
}

#[test]
#[ignore = "Docker corpus"]
fn analyses_equal_their_oracles_on_the_corpus() {
    corpus::programs(compare);
}
