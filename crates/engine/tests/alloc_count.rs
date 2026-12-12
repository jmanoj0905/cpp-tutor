//! Hot-path rule: no per-value heap allocation in decode. A counting
//! global allocator measures one warm decode of a row holding 200 strings
//! (100 SSO, 100 heap) and a 2000-element deque (about 4,000 values plus
//! their chars): the count must stay a small constant, far below the value
//! count, so a per-string or per-element allocation fails it. A second row
//! (`stl_nodes.cpp`) does the same for the node containers: a 140-node
//! list (past the heap depth limit), a 40-entry `unordered_map` and maps.

use engine::decode::{Inputs, StepDecoder};
use engine::frames::CallSites;
use engine::model::CellArena;
use engine::program::Program;
use engine::steps::build_steps_for_trace;
use flate2::read::GzDecoder;
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Only the measuring thread counts (tests run in parallel).
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn count() {
    if COUNTING.with(|c| c.get()) {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{file}.gz"));
    let gz = std::fs::read(&p).unwrap();
    let mut out = Vec::new();
    GzDecoder::new(&gz[..]).read_to_end(&mut out).unwrap();
    out
}

/// Allocations for one warm decode of the last row on `ret_line` of
/// recording `name` (after three warm-up decodes), and its cell count.
fn warm_row(name: &str, ret_needle: &str) -> (usize, usize) {
    let src_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/{name}.cpp"));
    let src = std::fs::read_to_string(&src_path).unwrap();
    let ret = src.lines().position(|l| l.contains(ret_needle)).unwrap() as i32 + 1;
    let (exe, log) = (data(&format!("{name}.exe")), data(&format!("{name}.tlog")));
    let prog = Program::load(&exe, &log).unwrap();
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let seq = build_steps_for_trace(&trace, &prog.model, &prog.syms, &src, |_| 0);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let row = (0..seq.rows.len())
        .rposition(|i| seq.rows[i].line == ret)
        .unwrap();
    let mut dec = StepDecoder::default();
    let mut arena = CellArena::default();
    // Warm up every reused buffer.
    let mut cells = 0;
    for _ in 0..3 {
        let m = dec.decode_step(inp, &seq, row, &mut arena);
        cells = m.cells.len();
        arena = m.into_arena();
    }
    let before = ALLOCS.load(Ordering::Relaxed);
    COUNTING.with(|c| c.set(true));
    let m = dec.decode_step(inp, &seq, row, &mut arena);
    COUNTING.with(|c| c.set(false));
    let n = ALLOCS.load(Ordering::Relaxed) - before;
    drop(m);
    (n, cells)
}

#[test]
fn warm_decode_allocates_per_row_not_per_value() {
    let (n, cells) = warm_row("stl_allocs", "return (int)");
    assert!(cells > 4000, "{cells} cells");
    eprintln!("warm row: {n} allocations, {cells} cells");
    assert!(n < 64, "{n} allocations for one warm row of {cells} cells");
}

#[test]
fn warm_node_container_decode_allocates_per_row_not_per_node() {
    let (n, cells) = warm_row("stl_nodes", "int t = total(m);");
    assert!(cells > 1000, "{cells} cells");
    eprintln!("warm node row: {n} allocations, {cells} cells");
    assert!(n < 64, "{n} allocations for one warm row of {cells} cells");
}
