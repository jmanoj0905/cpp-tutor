//! Contiguous containers and adaptors (`viz/stl/contiguous.ts`,
//! `adaptor.ts`, `structLike.ts`) against a real recording of
//! `tests/data/stl_contiguous.cpp` (see `regen.sh`). Every expectation
//! below was read off today's pipeline for the same program (the GCC 13
//! tracer image, then `normalizeMemory` via `exportVisual.test.ts`), which
//! the engine matches row for row up to the gate's step classes.

use cpp_tutor_cli::jsonv::{self, Json};
use engine::decode::{stl, Inputs, Registry, StepDecoder};
use engine::frames::CallSites;
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{build_steps_for_trace, StepSequence};
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::PathBuf;

const SRC: &str = "crates/engine/tests/data/stl_contiguous.cpp";

fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{file}.gz"));
    let gz = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    GzDecoder::new(&gz[..]).read_to_end(&mut out).unwrap();
    out
}

fn source() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(SRC);
    std::fs::read_to_string(&p).unwrap()
}

fn line_of(needle: &str) -> i32 {
    source()
        .lines()
        .position(|l| l.contains(needle))
        .map(|i| i as i32 + 1)
        .unwrap_or_else(|| panic!("{needle:?} not in {SRC}"))
}

struct Decoded {
    rows: Vec<(i32, &'static str)>,
    mem: Vec<Json>,
}

impl Decoded {
    fn at(&self, line: i32, ev: &str) -> &Json {
        let i = self
            .rows
            .iter()
            .rposition(|&(l, e)| l == line && e == ev)
            .unwrap_or_else(|| panic!("no {ev} row on line {line}: {:?}", self.rows));
        &self.mem[i]
    }
}

/// Every row's memory, decoded by `dec`.
fn decode_with(dec: &mut StepDecoder) -> Decoded {
    let (exe, log) = (data("stl_contiguous.exe"), data("stl_contiguous.tlog"));
    let prog = Program::load(&exe, &log).unwrap();
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let seq: StepSequence =
        build_steps_for_trace(&trace, &prog.model, &prog.syms, &source(), |_| 0);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let mut arena = CellArena::default();
    let mut w = JsonWriter::new();
    let mut mem = Vec::new();
    for i in 0..seq.rows.len() {
        let m = dec.decode_step(inp, &seq, i, &mut arena);
        w.clear();
        write_memory_json(&m, &mut w);
        arena = m.into_arena();
        mem.push(jsonv::parse(w.as_str()).unwrap());
    }
    let rows = (0..seq.rows.len())
        .map(|i| (seq.rows[i].line, seq.event_name(i)))
        .collect();
    Decoded { rows, mem }
}

fn decode() -> Decoded {
    decode_with(&mut StepDecoder::default())
}

fn arr<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_arr).unwrap_or(&[])
}

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

fn num(j: &Json, k: &str) -> Option<f64> {
    j.get(k).and_then(Json::as_f64)
}

fn local<'a>(m: &'a Json, name: &str) -> &'a Json {
    let f = arr(m, "frames").last().expect("a frame");
    arr(f, "cells")
        .iter()
        .find(|c| s(c, "name") == name)
        .unwrap_or_else(|| panic!("no local {name}: {}", f.to_text()))
}

fn kids(c: &Json) -> &[Json] {
    arr(c, "children")
}

fn dvs(c: &Json) -> Vec<&str> {
    kids(c).iter().map(|k| s(k, "displayValue")).collect()
}

/// The row just before `total(v)` runs: every container is built.
fn full(d: &Decoded) -> &Json {
    d.at(line_of("int t = total(v);"), "step_line")
}

#[test]
fn vector_children_are_logical_and_the_buffer_hidden() {
    let d = decode();
    let m = full(&d);
    let v = local(m, "v");
    assert_eq!(s(v, "kind"), "container");
    assert_eq!(s(v, "containerKind"), "vector");
    assert_eq!(s(v, "displayValue"), "vector<int> \u{b7} 3");
    assert_eq!(s(v, "elementType"), "int");
    assert_eq!(num(v, "length"), Some(3.0));
    // The struct's own encoding stays the container's rawValue.
    let raw = v.get("rawValue").and_then(Json::as_arr).unwrap();
    assert_eq!(raw[0].as_str(), Some("C_STRUCT"));
    // `v[1]`, keyed by position, its heap cell otherwise as decoded.
    let id = s(v, "id");
    let k1 = &kids(v)[1];
    assert_eq!(s(k1, "id"), format!("{id}-1"));
    assert_eq!(s(k1, "name"), "[1]");
    assert_eq!(s(k1, "source"), "heap");
    assert_eq!(s(k1, "displayValue"), "20");
    // The inlined buffer is consumed: no heap root at its address.
    let buf = s(&kids(v)[0], "address");
    assert!(arr(m, "heap").iter().all(|h| s(h, "address") != buf));
    // A pointer into it resolves against the visible tree: `v[1]`.
    let p = local(m, "p");
    assert_eq!(s(p, "targetId"), format!("{id}-1"));
    assert_eq!(p.get("unresolved"), Some(&Json::Bool(false)));
    assert!(arr(m, "links")
        .iter()
        .any(|l| s(l, "fromName") == "p" && s(l, "toId") == format!("{id}-1")));
    // No placeholders field anywhere: absent, never false.
    assert!(!m.to_text().contains("placeholders"));
}

#[test]
fn a_container_inside_a_heap_value_inlines_the_raw_buffer() {
    let d = decode();
    let m = full(&d);
    // On the stack, the buffer is the decoded heap: pairs are containers.
    let prs = local(m, "prs");
    let p0 = &kids(prs)[0];
    assert_eq!(s(p0, "containerKind"), "pair");
    assert_eq!(s(p0, "displayValue"), "(1, 2)");
    assert_eq!(s(&kids(p0)[1], "id"), format!("{}-0-second", s(prs, "id")));
    // `adj[0]` is decoded inside the heap pass, which saw the raw heap:
    // its pairs are plain structs (base class first), rebased under `adj`.
    let adj = local(m, "adj");
    let inner = &kids(adj)[0];
    assert_eq!(
        s(inner, "displayValue"),
        "vector<std::pair<int, int>> \u{b7} 1"
    );
    let pair = &kids(inner)[0];
    assert_eq!(s(pair, "kind"), "struct");
    assert_eq!(s(pair, "id"), format!("{}-0-0", s(adj, "id")));
    let names: Vec<&str> = kids(pair).iter().map(|k| s(k, "name")).collect();
    assert_eq!(names, ["<anon_field>", "first", "second"]);
    assert_eq!(
        s(&kids(pair)[1], "id"),
        format!("{}-0-0-first", s(adj, "id"))
    );
    assert_eq!(
        s(&kids(adj)[1], "displayValue"),
        "vector<std::pair<int, int>> \u{b7} 0"
    );
}

#[test]
fn strings_short_and_long() {
    let d = decode();
    let m = full(&d);
    let sso = local(m, "sso");
    assert_eq!(s(sso, "containerKind"), "string");
    assert_eq!(s(sso, "displayValue"), "\"hi\"");
    assert_eq!(s(sso, "elementType"), "char");
    assert_eq!(dvs(sso), ["h", "i"]);
    let c1 = &kids(sso)[1];
    assert_eq!(s(c1, "id"), format!("{}-1", s(sso, "id")));
    assert_eq!(s(c1, "type"), "char");
    assert_eq!(s(c1, "source"), "stack");
    // SSO: the chars are the object's own `_M_local_buf`.
    let base = u64::from_str_radix(&s(sso, "address")[2..], 16).unwrap();
    let a1 = u64::from_str_radix(&s(c1, "address")[2..], 16).unwrap();
    assert!(a1 > base && a1 < base + 32);
    let raw = c1.get("rawValue").and_then(Json::as_arr).unwrap();
    assert_eq!(raw[3].as_f64(), Some(b'i' as f64));

    let l = local(m, "longs");
    assert_eq!(s(l, "displayValue"), "\"a string longer than fifteen\"");
    assert_eq!(num(l, "length"), Some(28.0));
    let buf = s(&kids(l)[0], "address");
    assert!(arr(m, "heap").iter().all(|h| s(h, "address") != buf));
}

#[test]
fn bitset_array_and_tuple() {
    let d = decode();
    let m = full(&d);
    let bs = local(m, "bs");
    assert_eq!(s(bs, "displayValue"), "00000101");
    assert_eq!(s(bs, "elementType"), "bit");
    let b5 = &kids(bs)[5];
    assert_eq!(s(b5, "id"), format!("{}-5", s(bs, "id")));
    assert_eq!(s(b5, "displayValue"), "1");
    assert_eq!(b5.get("address"), Some(&Json::Null));
    assert_eq!(b5.get("rawValue"), Some(&Json::Str("1".into())));

    let a = local(m, "arr");
    assert_eq!(s(a, "displayValue"), "array<int> \u{b7} 3");
    assert_eq!(dvs(a), ["7", "8", "9"]);
    assert_eq!(s(&kids(a)[2], "id"), format!("{}-2", s(a, "id")));

    let tp = local(m, "tp");
    assert_eq!(s(tp, "displayValue"), "(1, 2, 3)");
    assert_eq!(num(tp, "length"), Some(3.0));
    assert_eq!(tp.get("elementType"), None);
    // In index order, though libstdc++ lays the elements out reversed.
    assert_eq!(dvs(tp), ["1", "2", "3"]);
    let addr = |k: &Json| u64::from_str_radix(&s(k, "address")[2..], 16).unwrap();
    assert!(addr(&kids(tp)[0]) > addr(&kids(tp)[2]));
}

#[test]
fn deque_and_adaptors() {
    let d = decode();
    let m = full(&d);
    let dq = local(m, "dq");
    assert_eq!(s(dq, "displayValue"), "deque<int> \u{b7} 2");
    assert_eq!(dvs(dq), ["0", "1"]);

    let st = local(m, "st");
    assert_eq!(s(st, "containerKind"), "stack");
    assert_eq!(s(st, "note"), "top = last");
    assert_eq!(s(st, "elementType"), "int");
    assert_eq!(s(st, "displayValue"), "stack<int> \u{b7} 1");
    // Re-adopted under the adaptor, not under its member `c`.
    assert_eq!(s(&kids(st)[0], "id"), format!("{}-0", s(st, "id")));

    let q = local(m, "q");
    assert_eq!(s(q, "note"), "front \u{2192} back");
    assert_eq!(dvs(q), ["5"]);

    let pq = local(m, "pq");
    assert_eq!(s(pq, "containerKind"), "priority_queue");
    assert_eq!(s(pq, "heapKind"), "min");
    assert_eq!(s(pq, "note"), "heap; top = [0]");
    assert_eq!(dvs(pq), ["1", "3"]);
    assert_eq!(st.get("heapKind"), None);
}

#[test]
fn vector_bool_bits() {
    let d = decode();
    let m = full(&d);
    let b = local(m, "bits");
    assert_eq!(s(b, "displayValue"), "vector<bool> \u{b7} 3");
    assert_eq!(s(b, "elementType"), "bool");
    // `vector<bool>(3, true)` fills whole words with ones: 2^64 - 1, which
    // today's display rounds to 18446744073709552000 (JavaScript's
    // String()), and `BigInt` of that has bits 0..6 clear. Today shows
    // false, so the engine does too.
    assert_eq!(dvs(b), ["false", "false", "false"]);
    let k = &kids(b)[2];
    assert_eq!(s(k, "id"), format!("{}-2", s(b, "id")));
    assert_eq!(k.get("address"), Some(&Json::Null));
    assert_eq!(k.get("rawValue"), Some(&Json::Bool(false)));
}

#[test]
fn a_call_rows_callee_claims_its_own_buffers() {
    let d = decode();
    // The callee is decoded from the next step's memory, which claims
    // nothing through pointers; its by-value copy's buffer is claimed and
    // decoded from that memory for the container, and stays hidden.
    // (Ruling: as the golden for dp/min-cost-stairs shows. A fresh trace of
    // this program shows `· 0` on this call row; see task-9-report.md.)
    let call = d.at(line_of("int total(vector<int> xs) {"), "call");
    let xs = local(call, "xs");
    assert_eq!(s(xs, "displayValue"), "vector<int> \u{b7} 3");
    assert_eq!(dvs(xs), ["10", "20", "30"]);
    let buf = s(&kids(xs)[0], "address");
    assert!(arr(call, "heap").iter().all(|h| s(h, "address") != buf));
    let next = d.at(line_of("int s = 0;"), "step_line");
    assert_eq!(s(local(next, "xs"), "displayValue"), "vector<int> \u{b7} 3");
}

#[test]
fn registering_later_drops_the_dispatch_cache() {
    // One model throughout, so only the registry's id can renew the cache.
    let (exe, log) = (data("stl_contiguous.exe"), data("stl_contiguous.tlog"));
    let prog = Program::load(&exe, &log).unwrap();
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let seq = build_steps_for_trace(&trace, &prog.model, &prog.syms, &source(), |_| 0);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let row = (0..seq.rows.len())
        .rposition(|i| seq.rows[i].line == line_of("int t = total(v);"))
        .unwrap();
    let v_kind = |dec: &mut StepDecoder| {
        let m = dec.decode_step(inp, &seq, row, &mut CellArena::default());
        let mut w = JsonWriter::new();
        write_memory_json(&m, &mut w);
        let j = jsonv::parse(w.as_str()).unwrap();
        s(local(&j, "v"), "kind").to_string()
    };
    // Without the STL decoders `v` is the raw struct...
    let mut dec = StepDecoder::new(Registry::default());
    assert_eq!(v_kind(&mut dec), "struct");
    // ...and the same decoder, once they are registered, decodes it: the
    // dispatch it cached was keyed by the old registry.
    dec.register(Box::new(stl::StlDecoder));
    assert_eq!(v_kind(&mut dec), "container");
}
