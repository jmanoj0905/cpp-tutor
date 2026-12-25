//! The step builder's fingerprint (`hash_memory`, straight from the decoded
//! cells) partitions rows exactly as the hash of their visual JSON does,
//! and building the steps with either gives the same sequence. Real
//! recordings, including a capped one (`bench_10k` runs into MAX_STEPS,
//! so the loop check fingerprints its rows).

use engine::decode::{hash_json, Inputs, StepDecoder};
use engine::frames::{frames_at, CallSites};
use engine::json::JsonWriter;
use engine::model::{hash_memory, write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{
    build_model_steps, build_steps, fingerprint, StepRow, StepSequence, DISPLAY_CAP,
};
use flate2::read::GzDecoder;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;

fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(file);
    let gz = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    GzDecoder::new(&gz[..]).read_to_end(&mut out).unwrap();
    out
}

fn source(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The previous builder: rows fingerprinted by their JSON's hash.
fn json_steps<'a>(inp: Inputs<'a, '_>, src: &str) -> StepSequence<'a> {
    let dec = RefCell::new((
        StepDecoder::default(),
        CellArena::default(),
        JsonWriter::new(),
    ));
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

/// Checks recording `name` (source at `src`); returns (rows, capped).
fn check(name: &str, src: &str) -> (usize, bool) {
    let (exe, log) = (
        data(&format!("{name}.exe.gz")),
        data(&format!("{name}.tlog.gz")),
    );
    let src = source(src);
    let prog = Program::load(&exe, &log).unwrap();
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let a = build_model_steps(inp, &src, None, DISPLAY_CAP);
    let b = json_steps(inp, &src);
    let key = |s: &StepSequence| {
        let rows: Vec<(u32, i32)> = s.rows.iter().map(|r| (r.raw, r.line)).collect();
        (
            rows,
            s.label.map(|l| l.event_name()),
            s.label.map(|l| l.message()),
        )
    };
    assert_eq!(key(&a), key(&b), "{name}: step sequences differ");

    // Both hashes induce the same equality relation on the rows.
    let mut dec = StepDecoder::default();
    let mut arena = CellArena::default();
    let mut w = JsonWriter::new();
    let (mut j2c, mut c2j) = (HashMap::new(), HashMap::new());
    for (i, row) in a.rows.iter().enumerate() {
        let m = dec.decode_row(inp, row, &mut arena);
        let ch = hash_memory(&m);
        w.clear();
        write_memory_json(&m, &mut w);
        let jh = hash_json(w.as_str());
        arena = m.into_arena();
        assert_eq!(
            *j2c.entry(jh).or_insert(ch),
            ch,
            "{name} row {i}: equal JSON, unequal cell hash"
        );
        assert_eq!(
            *c2j.entry(ch).or_insert(jh),
            jh,
            "{name} row {i}: equal cell hash, unequal JSON"
        );
    }
    assert!(j2c.len() > 1, "{name}: rows should differ");
    (a.rows.len(), trace.max_steps_exceeded())
}

#[test]
fn model_hash_partitions_rows_like_their_json() {
    let cases = [
        ("fib", "tests/fixtures/recursion/fib.cpp"),
        ("decode_core", "crates/engine/tests/data/decode_core.cpp"),
        (
            "stl_contiguous",
            "crates/engine/tests/data/stl_contiguous.cpp",
        ),
        ("stl_nodes", "crates/engine/tests/data/stl_nodes.cpp"),
        ("pointerlike", "crates/engine/tests/data/pointerlike.cpp"),
        (
            "shortestPathDAG",
            "tests/fixtures/graph/shortestPathDAG.cpp",
        ),
    ];
    for (name, src) in cases {
        check(name, src);
    }
    // Capped at MAX_STEPS with no spin: the loop check fingerprints rows.
    let (rows, capped) = check("long_run", "tests/equivalence/long_run.cpp");
    assert!(
        capped && rows > 100,
        "long_run: {rows} rows, capped {capped}"
    );
}

/// The capped 10k-value recording: 1,879 rows of 11,514 cells (minutes
/// unoptimised, so release builds only).
#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: run with --release")]
fn model_hash_partitions_capped_bench_rows_like_their_json() {
    let (_, capped) = check("bench_10k", "crates/engine/tests/data/bench_10k.cpp");
    assert!(capped);
}
