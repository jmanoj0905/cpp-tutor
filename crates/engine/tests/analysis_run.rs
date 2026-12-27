//! Whole-trace passes run side by side, and told to stop.
// `programs` and its like serve other tests.
#[allow(dead_code)]
#[path = "oracle/corpus.rs"]
mod corpus;

use engine::{
    analysis::{
        calls::{build_call_tree, build_call_tree_until, CallTree},
        dp::*,
        graph::{History, HistoryFacts},
        shapes::{confirm_shape_types, confirm_shape_types_until, ShapeInfo},
        Stop,
    },
    stream::ModelStream,
    LiveSession, Session,
};
use runner::{Limits, LiveFiles};
use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant},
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

/// What every pass finds, from the functions that keep nothing in the session.
struct Direct {
    calls: CallTree,
    shapes: ShapeInfo,
    graph: HistoryFacts,
    tables: HashMap<String, TrackedTable>,
    candidates: Vec<String>,
    /// Of each candidate, in order.
    logs: Vec<(ReadSteps, DpCone)>,
}

impl Direct {
    fn of(s: &Session) -> Self {
        let dp = DpAnalysis::build(s);
        let logs = dp.candidates.iter();
        Direct {
            calls: build_call_tree(s),
            shapes: confirm_shape_types(s),
            graph: History::build(s).facts(),
            candidates: ids(&dp),
            logs: logs
                .map(|c| (collect_read_steps(s, c), build_cone(s, c)))
                .collect(),
            tables: dp.tables,
        }
    }

    /// Compares every result `s` has stored, and only those.
    fn check(&self, s: &Session, at: &str) {
        let [calls, shapes, graph, dp] = s.analysed();
        if calls {
            assert_eq!(s.call_tree(), &self.calls, "{at}");
        }
        if shapes {
            let info = s.shape_info();
            assert_eq!(info.confirmed, self.shapes.confirmed, "{at}");
            assert_eq!(info.first_seen, self.shapes.first_seen, "{at}");
            assert_eq!(info.self_names, self.shapes.self_names, "{at}");
        }
        if graph {
            assert_eq!(s.graph_history().facts(), self.graph, "{at}");
        }
        if dp {
            let dp = s.dp();
            assert_eq!(dp.tables, self.tables, "{at}");
            assert_eq!(ids(dp), self.candidates, "{at}");
            for (c, (reads, cone)) in dp.candidates.iter().zip(&self.logs) {
                assert_eq!(&*dp.read_steps(s, c), reads, "{at} {}", c.cell_id);
                assert_eq!(&*dp.cone(s, c), cone, "{at} {}", c.cell_id);
            }
        }
    }
}

fn ids(dp: &DpAnalysis) -> Vec<String> {
    dp.candidates.iter().map(|c| c.cell_id.clone()).collect()
}

#[test]
fn a_stopped_analysis_stores_nothing_and_a_later_one_is_whole() {
    corpus::recordings(|name, s| {
        let stop = Stop::default();
        stop.set();
        assert!(s.analyse_calls(&stop).is_none() && s.analyse_rest(&stop).is_none());
        assert_eq!(s.analysed(), [false; 4], "{name}");
        let go = Stop::default();
        s.analyse_calls(&go).unwrap();
        assert_eq!(s.analysed(), [true, false, false, false], "{name}");
        s.analyse_rest(&go).unwrap();
        assert_eq!(s.analysed(), [true; 4], "{name}");
    });
}

#[test]
fn what_is_stored_is_not_computed_again() {
    let (go, stop) = (Stop::default(), stopped());
    let mut with_candidates = 0;
    corpus::recordings(|name, s| {
        let calls: *const CallTree = s.call_tree();
        let (shapes, graph, dp): (*const ShapeInfo, *const History, *const DpAnalysis) =
            (s.shape_info(), s.graph_history(), s.dp());
        // Only the candidates' reads and cones are missing now.
        let none = s.dp().candidates.is_empty();
        assert_eq!(s.analyse_rest(&stop).is_some(), none, "{name}");
        with_candidates += usize::from(!none);
        s.analyse_rest(&go).unwrap();
        // Nothing is left to do, so nothing asks whether to stop.
        assert!(s.analyse_rest(&stop).is_some(), "{name}");
        assert!(std::ptr::eq(s.analyse_calls(&stop).unwrap(), calls));
        assert!(std::ptr::eq(s.shape_info(), shapes));
        assert!(std::ptr::eq(s.graph_history(), graph));
        assert!(std::ptr::eq(s.dp(), dp));
    });
    assert!(with_candidates > 0, "no candidate to try");
}

#[test]
fn parallel_results_equal_the_serial_ones() {
    let mut direct: HashMap<String, Direct> = HashMap::new();
    let mut candidates = 0;
    for round in 0..5 {
        corpus::recordings(|name, s| {
            let want = direct
                .entry(name.to_owned())
                .or_insert_with(|| Direct::of(s));
            assert_eq!(s.analysed(), [false; 4], "{name}");
            let go = Stop::default();
            s.analyse_calls(&go).unwrap();
            s.analyse_rest(&go).unwrap();
            assert_eq!(s.analysed(), [true; 4], "{name}");
            want.check(s, &format!("{name}, round {round}"));
            candidates += want.candidates.len();
        });
    }
    assert!(candidates > 0, "no candidate to compare");
}

#[test]
fn stopping_midway_ends_soon() {
    let direct = Direct::of(&corpus::open("bench_10k"));
    for ms in [0, 1, 2, 5, 10] {
        let s = corpus::open("bench_10k");
        let stop = Stop::default();
        let start = Barrier::new(2);
        let (done, ended, set) = thread::scope(|scope| {
            let stopper = scope.spawn(|| {
                start.wait();
                thread::sleep(Duration::from_millis(ms));
                let set = Instant::now();
                stop.set();
                set
            });
            start.wait();
            let done = s.analyse_rest(&stop);
            (done, Instant::now(), stopper.join().unwrap())
        });
        // Zero when the passes were done before the stop came.
        let late = ended.saturating_duration_since(set);
        assert!(late < Duration::from_millis(100), "{ms} ms: {late:?} late");
        if done.is_some() {
            assert_eq!(s.analysed(), [false, true, true, true], "{ms} ms");
        }
        direct.check(&s, &format!("stopped after {ms} ms"));
        // What was stored does not spoil a later run.
        s.analyse_rest(&Stop::default()).unwrap();
        assert_eq!(s.analysed(), [false, true, true, true], "{ms} ms");
        direct.check(&s, &format!("resumed after {ms} ms"));
    }
}

/// `fib` while it records: at its first row, and half way.
fn cut_runs() -> [Arc<Session>; 2] {
    let dir = std::env::temp_dir().join(format!("cpp-analysis-run-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("run.tlog");
    let bytes = corpus::data("fib.tlog");
    fs::write(&path, &bytes).unwrap();
    let files = LiveFiles {
        exe: corpus::data("fib.exe"),
        log: fs::File::open(&path).unwrap(),
    };
    fs::remove_dir_all(&dir).unwrap();
    let source = fs::read_to_string(corpus::source_of("fib")).unwrap();
    let half = corpus::open("fib").rows() / 2;
    let mut live = LiveSession::new(source.into(), Arc::new(files), Limits::legacy());
    let mut at = 0;
    [1, half].map(|rows| {
        while live.advance(at).unwrap().rows < rows {
            assert!(at < bytes.len() as u64, "the log ended before row {rows}");
            at += 16;
        }
        live.publish().unwrap()
    })
}

#[test]
fn a_one_row_run_and_a_cut_run_are_analysed() {
    let [first, half] = cut_runs();
    assert_eq!(first.rows(), 1);
    assert!(half.rows() > 1 && !half.is_final());
    for s in [first, half] {
        let go = Stop::default();
        let at = format!("{} rows", s.rows());
        assert!(!s.analyse_calls(&go).unwrap().nodes.is_empty(), "{at}");
        s.analyse_rest(&go).unwrap();
        assert_eq!(s.analysed(), [true; 4], "{at}");
        Direct::of(&s).check(&s, &at);
    }
}
