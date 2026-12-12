//! Decode budgets (spec "Budgets"), single core:
//!
//! - `seek_decode_10k_values`: `seek` + decode of one step showing over 10k
//!   values, < 1 ms. The step is the synthetic `tests/data/bench_10k.cpp`
//!   row with the most cells, furthest from a checkpoint among those (the
//!   longest replay).
//! - `full_json_shortest_path_dag`: the visual model JSON of every step of
//!   shortestPathDAG (today's largest fixture), < 20 ms.
//!
//! Steps are built once, outside the timed loops, with the gate's
//! fingerprint (the decoded model's JSON hash). `index_*` and
//! `seek_decode_json_10k_values` are informational.

use criterion::{criterion_group, criterion_main, Criterion};
use engine::decode::{hash_json, Inputs, StepDecoder};
use engine::frames::{frames_at, CallSites};
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{build_steps, fingerprint, StepRow, StepSequence};
use engine::CHECKPOINT_EVERY;
use flate2::read::GzDecoder;
use std::cell::RefCell;
use std::hint::black_box;
use std::io::Read;
use std::path::PathBuf;

fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(file);
    if file.ends_with(".gz") {
        let gz = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let mut out = Vec::new();
        GzDecoder::new(&gz[..]).read_to_end(&mut out).unwrap();
        out
    } else {
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }
}

fn source(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The gate's step sequence: rows fingerprinted by their model's JSON.
fn steps<'a>(inp: Inputs<'a, '_>, src: &str) -> StepSequence<'a> {
    let dec = RefCell::new((StepDecoder::default(), CellArena::default(), JsonWriter::new()));
    let fp = |row: &StepRow| -> u64 {
        let mut g = dec.borrow_mut();
        let (d, arena, w) = &mut *g;
        let mem = d.decode_row(inp, row, arena);
        w.clear();
        write_memory_json(&mem, w);
        *arena = mem.into_arena();
        fingerprint(row, hash_json(w.as_str()))
    };
    let (trace, model, syms, sites) = (inp.trace, inp.model, inp.syms, inp.sites);
    build_steps(
        trace,
        |i| frames_at(trace, model, syms, sites, i, &trace.seek(i)),
        fp,
        src,
    )
}

fn bench_10k(c: &mut Criterion) {
    let (exe, log) = (data("bench_10k.exe.gz"), data("bench_10k.tlog.gz"));
    let src = data("bench_10k.cpp");
    let src = String::from_utf8(src).unwrap();
    let prog = Program::load(&exe, &log).unwrap();
    c.bench_function("index_bench_10k", |b| b.iter(|| prog.trace(black_box(&log)).unwrap()));
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let seq = steps(inp, &src);
    let mut dec = StepDecoder::default();
    let mut arena = CellArena::default();
    // The row with the most cells; among those, the furthest from a
    // checkpoint (the longest replay).
    let mut best = (0usize, 0usize, 0usize);
    for (i, row) in seq.rows.iter().enumerate() {
        let m = dec.decode_row(inp, row, &mut arena);
        let n = m.cells.len();
        arena = m.into_arena();
        // Steps replayed by `seek`: checkpoint 0 is taken after step 0.
        let raw = row.raw as usize;
        let gap = if raw < CHECKPOINT_EVERY {
            raw.saturating_sub(1)
        } else {
            raw % CHECKPOINT_EVERY
        };
        if (n, gap) > (best.1, best.2) {
            best = (i, n, gap);
        }
    }
    let row = &seq.rows[best.0];
    eprintln!(
        "bench_10k: {} raw steps, {} rows; row {} (raw {}) has {} cells, {} steps replayed from a checkpoint",
        trace.len(),
        seq.rows.len(),
        best.0,
        row.raw,
        best.1,
        best.2
    );
    assert!(best.1 > 10_000, "the bench row must show over 10k values");
    c.bench_function("seek_decode_10k_values", |b| {
        b.iter(|| {
            let m = dec.decode_row(inp, black_box(row), &mut arena);
            let n = m.cells.len();
            arena = m.into_arena();
            n
        })
    });
    let mut w = JsonWriter::new();
    c.bench_function("seek_decode_json_10k_values", |b| {
        b.iter(|| {
            let m = dec.decode_row(inp, black_box(row), &mut arena);
            w.clear();
            write_memory_json(&m, &mut w);
            arena = m.into_arena();
            w.as_str().len()
        })
    });
}

fn bench_dag(c: &mut Criterion) {
    let (exe, log) = (data("shortestPathDAG.exe.gz"), data("shortestPathDAG.tlog.gz"));
    let src = source("frontend/tests/fixtures/graph/shortestPathDAG.cpp");
    let prog = Program::load(&exe, &log).unwrap();
    c.bench_function("index_shortest_path_dag", |b| {
        b.iter(|| prog.trace(black_box(&log)).unwrap())
    });
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let seq = steps(inp, &src);
    eprintln!("shortestPathDAG: {} raw steps, {} rows", trace.len(), seq.rows.len());
    let mut dec = StepDecoder::default();
    let mut arena = CellArena::default();
    let mut w = JsonWriter::new();
    c.bench_function("full_json_shortest_path_dag", |b| {
        b.iter(|| {
            w.clear();
            w.begin_array();
            for i in 0..seq.rows.len() {
                let m = dec.decode_step(inp, &seq, i, &mut arena);
                write_memory_json(&m, &mut w);
                arena = m.into_arena();
            }
            w.end_array();
            w.as_str().len()
        })
    });
}

criterion_group!(benches, bench_10k, bench_dag);
criterion_main!(benches);
