//! Node containers (`viz/stl/nodeChain.ts`: list, forward_list, the
//! red-black trees and the hash tables) against a real recording of
//! `tests/data/stl_nodes.cpp` (see `regen.sh`). The same program traced by
//! today's pipeline (the GCC 13 tracer image, exported through
//! `exportVisual.test.ts`) and compared with the engine by the gate is
//! STEP-CLASSIFIED (S2, S5, V8) plus one IMPROVEMENT, the call row below:
//! every expectation here is what today's pipeline shows, except where a
//! test says otherwise.

use cpp_tutor_cli::jsonv::{self, Json};
use engine::decode::{Inputs, StepDecoder};
use engine::frames::CallSites;
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{build_steps_for_trace, StepSequence};
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::PathBuf;

const SRC: &str = "crates/engine/tests/data/stl_nodes.cpp";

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
    let (exe, log) = (data("stl_nodes.exe"), data("stl_nodes.tlog"));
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

/// The row just before `total(m)` runs: every container is built.
fn full(d: &Decoded) -> &Json {
    d.at(line_of("int t = total(m);"), "step_line")
}

/// The heap roots' shown types: only `vs`'s buffer (see
/// `a_tree_pattern_inside_a_vector_type_decodes_the_vector_as_a_set`)
/// stays visible once every node container consumed its nodes.
fn heap_types(m: &Json) -> Vec<&str> {
    arr(m, "heap")
        .iter()
        .map(|h| s(h, "displayValue"))
        .collect()
}

const ONLY_VS: [&str; 1] = ["set<int, std::less<int>, std::allocator<int> >[2]"];

#[test]
fn a_list_longer_than_the_heap_depth_limit_shows_every_node() {
    // 140 nodes: past the 128-deep claim recursion, the rest are deferred
    // blocks the walk decodes on demand.
    let d = decode();
    let m = full(&d);
    let big = local(m, "big");
    assert_eq!(s(big, "containerKind"), "list");
    assert_eq!(s(big, "displayValue"), "list<int> \u{b7} 140");
    assert_eq!(s(big, "elementType"), "int");
    assert_eq!(kids(big).len(), 140);
    let id = s(big, "id");
    for (i, k) in kids(big).iter().enumerate() {
        assert_eq!(s(k, "displayValue"), i.to_string());
        assert_eq!(s(k, "id"), format!("{id}-{i}"));
        assert_eq!(s(k, "name"), format!("[{i}]"));
        assert_eq!(s(k, "source"), "heap");
        assert_eq!(s(k, "type"), "int");
    }
    // Every node is consumed: nothing on the heap holds a node.
    assert_eq!(heap_types(m), ONLY_VS);
    assert!(big.get("placeholders").is_none());
    let fl = local(m, "fl");
    assert_eq!(s(fl, "displayValue"), "forward_list<int> \u{b7} 3");
    assert_eq!(dvs(fl), ["4", "5", "6"]);
}

#[test]
fn trees_walk_in_order_with_map_entries_relabelled() {
    let d = decode();
    let m = full(&d);
    let mp = local(m, "m");
    assert_eq!(s(mp, "displayValue"), "map<int,int> \u{b7} 3");
    assert_eq!(s(mp, "elementType"), "int,int");
    assert_eq!(dvs(mp), ["(1, 10)", "(2, 20)", "(3, 30)"]);
    let e0 = &kids(mp)[0];
    assert_eq!(s(e0, "containerKind"), "pair");
    // Renamed key/value; ids keep the rebased member names.
    let names: Vec<&str> = kids(e0).iter().map(|c| s(c, "name")).collect();
    assert_eq!(names, ["key", "value"]);
    assert_eq!(s(&kids(e0)[1], "id"), format!("{}-0-second", s(mp, "id")));
    let ms = local(m, "ms");
    assert_eq!(s(ms, "displayValue"), "multiset<int> \u{b7} 3");
    assert_eq!(dvs(ms), ["1", "1", "3"]);
    // A payload holding a container (decoded in the heap pass).
    let words = local(m, "words");
    assert_eq!(kids(words).len(), 2);
    let k0 = &kids(&kids(words)[0])[0];
    assert_eq!(s(k0, "name"), "key");
    assert_eq!(s(k0, "containerKind"), "string");
    let mv = local(m, "mv");
    let v0 = &kids(&kids(mv)[0])[1];
    assert_eq!(s(v0, "displayValue"), "vector<int> \u{b7} 2");
}

#[test]
fn a_hash_table_walks_its_node_chain() {
    let d = decode();
    let m = full(&d);
    let um = local(m, "um");
    assert_eq!(s(um, "containerKind"), "unordered_map");
    assert_eq!(s(um, "displayValue"), "unordered_map<int,int> \u{b7} 40");
    assert_eq!(kids(um).len(), 40);
    // Chain order, keyed by position (as `nodeChain.ts`).
    for (i, e) in kids(um).iter().enumerate() {
        assert_eq!(s(e, "id"), format!("{}-{i}", s(um, "id")));
        let k: i64 = s(&kids(e)[0], "displayValue").parse().unwrap();
        assert_eq!(s(&kids(e)[1], "displayValue"), (k * k).to_string());
    }
    // The bucket array is consumed too.
    assert_eq!(heap_types(m), ONLY_VS);
}

#[test]
fn a_tree_pattern_inside_a_vector_type_decodes_the_vector_as_a_set() {
    // `/\b(multimap|multiset|map|set)\s*</` matches `vector<std::set<…>>`
    // and the tree decoder comes first: today's view shows `vs` as an
    // empty `set` and leaves its buffer on the heap, where each element
    // (raw, as the heap pass saw it) is a set of its own.
    let d = decode();
    let m = full(&d);
    let vs = local(m, "vs");
    assert_eq!(s(vs, "containerKind"), "set");
    assert!(s(vs, "displayValue").starts_with("set<std::set<int"));
    assert!(kids(vs).is_empty());
    let root = arr(m, "heap")
        .iter()
        .find(|h| {
            kids(h)
                .first()
                .is_some_and(|e| s(e, "containerKind") == "set")
        })
        .expect("the vector's buffer on the heap");
    assert_eq!(dvs(root)[0], "set<int> \u{b7} 1");
}

#[test]
fn a_call_rows_by_value_map_claims_its_nodes_from_the_callee_step() {
    // The callee is decoded from the next step's memory, which claims
    // nothing through pointers; its nodes are claimed there by the walk.
    // Today's call row shows `map<int,int> · 3` with `?` placeholders (its
    // nodes were not on that point's heap): this is the gate's one
    // IMPROVEMENT for this program.
    let d = decode();
    let call = d.at(line_of("int total(map<int, int> m) {"), "call");
    let mp = local(call, "m");
    assert_eq!(s(mp, "displayValue"), "map<int,int> \u{b7} 3");
    assert_eq!(dvs(mp), ["(1, 10)", "(2, 20)", "(3, 30)"]);
    assert!(mp.get("placeholders").is_none());
}

#[test]
fn an_unwalkable_list_shows_an_unknown_count() {
    // At main's closing brace the destructors have run: `big`'s chain no
    // longer leads back to its sentinel and `_M_size` reads as no count,
    // so the count is unknown (`· ?`, no children, no length), as today.
    let d = decode();
    let ret = d.at(line_of("return t + (int)") + 1, "return");
    let big = local(ret, "big");
    assert_eq!(big.get("placeholders"), Some(&Json::Bool(true)));
    assert_eq!(s(big, "displayValue"), "list<int> \u{b7} ?");
    assert!(big.get("children").is_none());
    assert!(big.get("length").is_none());
    assert!(big.get("elementType").is_none());
}
