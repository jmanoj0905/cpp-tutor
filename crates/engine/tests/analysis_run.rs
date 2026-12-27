//! Whole-trace passes that are told to stop.
// These tests use only `recordings`; the other helpers serve other tests.
#[allow(dead_code)]
#[path = "oracle/corpus.rs"]
mod corpus;

use engine::{
    analysis::{
        calls::build_call_tree_until, dp::*, graph::History, shapes::confirm_shape_types_until,
        Stop,
    },
    stream::ModelStream,
};

fn stopped() -> Stop {
    let stop = Stop::default();
    stop.set();
    stop
}

#[test]
fn every_clone_of_a_stop_is_the_same_flag() {
    let stop = Stop::default();
    let held = stop.clone();
    assert!(!held.is_set());
    stop.set();
    assert!(held.is_set());
    assert!(!Stop::default().is_set());
}

#[test]
fn a_stopped_pass_returns_nothing() {
    let stop = stopped();
    corpus::recordings(|name, s| {
        let lines: Vec<String> = s.source().lines().map(str::to_owned).collect();
        let stmts = reassemble_statements(&lines);
        assert!(build_call_tree_until(s, &stop).is_none(), "{name}");
        assert!(confirm_shape_types_until(s, &stop).is_none(), "{name}");
        assert!(History::build_until(s, &stop).is_none(), "{name}");
        assert!(
            collect_writes_until(s, &lines, &stmts, &stop).is_none(),
            "{name}"
        );
        assert!(
            collect_keyed_writes_until(s, &lines, &stmts, &stop).is_none(),
            "{name}"
        );
    });
}

#[test]
fn read_steps_and_cones_stop() {
    let stop = stopped();
    let mut tables = 0;
    corpus::recordings(|name, s| {
        let dp = s.dp();
        for c in dp.tables.keys().filter_map(|id| dp.promote(id)) {
            let at = format!("{name} {}", c.cell_id);
            assert!(collect_read_steps_until(s, &c, &stop).is_none(), "{at}");
            assert!(build_cone_until(s, &c, &stop).is_none(), "{at}");
            tables += 1;
        }
    });
    assert!(tables > 0, "no table to try");
}

#[test]
fn a_stopped_stream_refuses_every_row() {
    let stop = stopped();
    let mut tried = false;
    corpus::recordings(|name, s| {
        if name != "long_run" {
            return;
        }
        tried = true;
        let last = s.rows() - 1;
        let mut stream = ModelStream::new(s);
        assert!(stream.advance_until(last, &stop).is_none());

        // The refused row was not taken for the current one.
        stream.advance_to(last);
        let full = s.model_at(last, &mut Default::default());
        let shown = |m: &engine::model::VisualMemory| -> Vec<String> {
            let cells = m.cells.all_cells().iter();
            cells
                .map(|c| m.cells.get(c.display_value).to_owned())
                .collect()
        };
        assert_eq!(shown(stream.model()), shown(&full));

        // Even a row that needs no replay is refused.
        assert!(stream.advance_until(last, &stop).is_none());
    });
    assert!(tried, "long_run is missing");
}
