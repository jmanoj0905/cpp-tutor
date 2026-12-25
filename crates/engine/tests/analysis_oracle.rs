//! The whole-trace analyses against their frozen full-decode versions.
#[path = "oracle/corpus.rs"]
mod corpus;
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
