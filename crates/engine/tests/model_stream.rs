//! A streamed model is the fully decoded one, on every recording at hand.
use engine::{
    model::{Addr, Cell, CellRange, Kind, VisualMemory},
    steps::Event,
    stream::{Change, ModelStream, SLOTS},
    Session,
};
use runner::{Limits, Recording};
use std::{collections::HashMap, path::PathBuf};

#[path = "oracle/corpus.rs"]
mod corpus;

fn addr(m: &VisualMemory, a: Option<Addr>) -> Option<String> {
    a.map(|a| match a {
        Addr::Num(n) => n.to_string(),
        Addr::Text(s) => m.cells.get(s).to_owned(),
    })
}
/// Everything of a cell but its raw value, which a stream does not keep up:
/// neither a rewritten cell's nor that of what encloses it.
fn check(a: &VisualMemory, b: &VisualMemory, x: &Cell, y: &Cell, at: &str) {
    let (sa, sb) = (|s| a.cells.get(s), |s| b.cells.get(s));
    assert_eq!(sa(x.id), sb(y.id), "{at}");
    let id = sa(x.id);
    assert_eq!(sa(x.display_value), sb(y.display_value), "{at} {id}");
    assert_eq!(sa(x.name), sb(y.name), "{at} {id}");
    assert_eq!((x.kind, x.source), (y.kind, y.source), "{at} {id}");
    assert_eq!(addr(a, x.address), addr(b, y.address), "{at} {id}");
    assert_eq!(
        addr(a, x.target_address),
        addr(b, y.target_address),
        "{at} {id}"
    );
    assert_eq!(x.target_id.map(sa), y.target_id.map(sb), "{at} {id}");
    assert_eq!(x.ty.map(sa), y.ty.map(sb), "{at} {id}");
    assert_eq!(
        x.container_kind.map(sa),
        y.container_kind.map(sb),
        "{at} {id}"
    );
    assert_eq!(x.element_type.map(sa), y.element_type.map(sb), "{at} {id}");
    assert_eq!(
        (x.length, x.unresolved, x.placeholders),
        (y.length, y.unresolved, y.placeholders),
        "{at} {id}"
    );
    assert_eq!(
        (x.internal, x.is_param, x.is_reference, x.heap_kind),
        (y.internal, y.is_param, y.is_reference, y.heap_kind),
        "{at} {id}"
    );
    assert_eq!(
        (x.type_id, x.sequence_end, x.pointee),
        (y.type_id, y.sequence_end, y.pointee),
        "{at} {id}"
    );
    assert_eq!(x.note.map(sa), y.note.map(sb), "{at} {id}");
    match (x.children, y.children) {
        (Some(p), Some(q)) => ranges(a, b, p, q, at),
        (p, q) => assert_eq!(p.is_some(), q.is_some(), "{at} {id}"),
    }
}
fn ranges(a: &VisualMemory, b: &VisualMemory, p: CellRange, q: CellRange, at: &str) {
    assert_eq!(p.len, q.len, "{at}");
    for (x, y) in a.cells.cells(p).iter().zip(b.cells.cells(q)) {
        check(a, b, x, y, at);
    }
}
fn same(a: &VisualMemory, b: &VisualMemory, at: &str) {
    ranges(a, b, a.globals, b.globals, at);
    ranges(a, b, a.heap, b.heap, at);
    assert_eq!(a.frames.len(), b.frames.len(), "{at}");
    for (x, y) in a.frames.iter().zip(&b.frames) {
        assert_eq!(a.cells.get(x.id), b.cells.get(y.id), "{at}");
        assert_eq!(a.cells.get(x.name), b.cells.get(y.name), "{at}");
        ranges(a, b, x.cells, y.cells, at);
    }
    assert_eq!(a.links.len(), b.links.len(), "{at}");
}
fn numbers(m: &VisualMemory) -> HashMap<(String, String), (u32, String)> {
    fn walk(m: &VisualMemory, r: CellRange, out: &mut HashMap<(String, String), (u32, String)>) {
        for i in r.indices() {
            let c = m.cells.cell(i as u32);
            if let (Kind::Scalar, Some(a)) = (c.kind, addr(m, c.address)) {
                let v = m.cells.get(c.display_value).to_owned();
                out.insert((a, m.cells.get(c.id).to_owned()), (i as u32, v));
            }
            if let Some(k) = c.children {
                walk(m, k, out);
            }
        }
    }
    let mut out = HashMap::new();
    for r in [m.globals, m.heap]
        .into_iter()
        .chain(m.frames.iter().map(|f| f.cells))
    {
        walk(m, r, &mut out);
    }
    out
}
/// Rows followed, and rows in all.
fn compare(s: &Session, name: &str) -> (usize, usize) {
    let mut followed = 0;
    for stride in [1, 3] {
        let mut stream = ModelStream::new(s);
        let mut arena = Default::default();
        // What each slot's cells showed, and what the last row's numbers did.
        let mut slots: Vec<Vec<String>> = vec![vec![]; SLOTS];
        let mut last = HashMap::new();
        let mut slot = 0;
        for i in (0..s.rows()).step_by(stride) {
            let at = format!("{name} row {i} by {stride}");
            let changed = match stream.advance_to(i) {
                Change::Whole => None,
                Change::Values(v) => Some(v.to_vec()),
            };
            followed += usize::from(stride == 1 && changed.is_some());
            let m = stream.model();
            let full = s.model_at(i, &mut arena);
            same(m, &full, &at);
            arena = full.into_arena();
            let shown: Vec<String> = m
                .cells
                .all_cells()
                .iter()
                .map(|c| m.cells.get(c.display_value).to_owned())
                .collect();
            let now = numbers(m);
            if let Some(changed) = changed {
                assert!(changed.is_sorted(), "{at}");
                for k in 0..shown.len() as u32 {
                    if shown[k as usize] != slots[stream.slot()][k as usize] {
                        assert!(changed.contains(&k), "{at} cell {k}");
                    }
                }
                for (key, (k, v)) in &now {
                    let scoped = slot != stream.slot() && key.1.starts_with("stack-");
                    if !scoped && last.get(key).is_some_and(|(_, w)| w != v) {
                        assert!(changed.contains(k), "{at} {key:?}");
                    }
                }
            }
            slot = stream.slot();
            slots[slot] = shown;
            last = now;
        }
    }
    (followed, s.rows())
}

#[test]
fn every_streamed_model_equals_its_full_decode() {
    let (mut followed, mut rows) = (0, 0);
    corpus::recordings(|name, s| {
        let (f, n) = compare(s, name);
        followed += f;
        rows += n;
    });
    // It has to be worth it: most steps only change numbers.
    assert!(followed * 2 > rows, "{followed} of {rows}");
}

#[test]
#[ignore = "Docker corpus"]
fn every_streamed_model_equals_its_full_decode_on_the_corpus() {
    corpus::programs(|name, s| {
        compare(s, name);
    });
}

/// The rows that are calls or returns.
fn calls_and_returns(s: &Session) -> usize {
    let event = |&i: &usize| matches!(s.row(i).event, Event::Call | Event::Return);
    (0..s.rows()).filter(event).count()
}

#[test]
fn calls_reuse_the_callers() {
    let s = corpus::open("fib");
    let mut stream = ModelStream::new(&s);
    for i in 0..s.rows() {
        stream.advance_to(i);
    }
    let (whole, calls) = (stream.decoded(), calls_and_returns(&s));
    assert!(stream.reused() > 0);
    assert!(whole * 10 < calls, "{whole} whole, {calls} calls");
}

/// Rows of `main` alone have no callers, so none count as reused.
#[test]
fn rows_without_callers_reuse_nothing() {
    let mut rows = 0;
    corpus::recordings(|name, s| {
        if (0..s.rows()).any(|i| s.row(i).frames.len() > 1) {
            return;
        }
        let mut stream = ModelStream::new(s);
        for i in 0..s.rows() {
            stream.advance_to(i);
        }
        assert_eq!(stream.reused(), 0, "{name}");
        rows += s.rows();
    });
    assert!(rows > 0);
}

/// Rows far apart, so that the memory between them is followed in one go.
#[test]
fn a_jump_over_calls_equals_a_full_decode() {
    let s = corpus::open("calls");
    let mut arena = Default::default();
    let mut reused = 0;
    for stride in [2, 5, 7, 11, 29] {
        let mut stream = ModelStream::new(&s);
        for i in (0..s.rows()).step_by(stride) {
            stream.advance_to(i);
            let full = s.model_at(i, &mut arena);
            same(stream.model(), &full, &format!("row {i} by {stride}"));
            arena = full.into_arena();
        }
        reused += stream.reused();
    }
    assert!(reused > 0);
}

/// A long program of the analysis snapshot, which nothing here writes to.
fn kept(name: &str) -> Session {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let dir = home.join(format!(".cache/cpp-tutor/analysis-snapshot/scale--{name}"));
    Session::open(&Recording {
        exe: dir.join("usercode.exe"),
        log: dir.join("run.tlog"),
        dir,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: Limits::raised(),
        stopped: None,
    })
    .unwrap()
}

#[test]
#[ignore = "analysis snapshot"]
fn long_recursions_equal_their_full_decodes() {
    for name in ["runaway", "fib22"] {
        let s = kept(name);
        let mut stream = ModelStream::new(&s);
        let mut arena = Default::default();
        for i in 0..s.rows() {
            stream.advance_to(i);
            if i % 97 == 0 || i + 1 == s.rows() {
                let full = s.model_at(i, &mut arena);
                same(stream.model(), &full, &format!("{name} row {i}"));
                arena = full.into_arena();
            }
        }
        let (whole, reused, calls) = (stream.decoded(), stream.reused(), calls_and_returns(&s));
        println!("{name}: {whole} whole, {reused} reused, {calls} calls and returns");
        assert!(whole * 10 < calls, "{name}: {whole} whole, {calls} calls");
    }
}
