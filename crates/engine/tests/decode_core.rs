//! Core value decoders against real recordings in `tests/data` (see
//! `regen.sh`): what today's `normalizeMemory` shows for C-level values.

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

fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{file}.gz"));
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

/// Every row's memory JSON of one recording, plus the rows' (line, event).
struct Decoded {
    rows: Vec<(i32, &'static str)>,
    mem: Vec<Json>,
}

fn decode_all(name: &str, src: &str) -> Decoded {
    let (exe, log) = (data(&format!("{name}.exe")), data(&format!("{name}.tlog")));
    decode_bytes(&exe, &log, &source(src))
}

fn decode_bytes(exe: &[u8], log: &[u8], src: &str) -> Decoded {
    let (exe, log) = (exe.to_vec(), log.to_vec());
    let prog = Program::load(&exe, &log).unwrap();
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let seq: StepSequence = build_steps_for_trace(&trace, &prog.model, &prog.syms, src, |_| 0);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let mut dec = StepDecoder::default();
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

impl Decoded {
    /// The last row on `line` with event `ev`.
    fn at(&self, line: i32, ev: &str) -> &Json {
        let i = self
            .rows
            .iter()
            .rposition(|&(l, e)| l == line && e == ev)
            .unwrap_or_else(|| panic!("no {ev} row on line {line}: {:?}", self.rows));
        &self.mem[i]
    }
}

fn arr<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_arr).unwrap_or(&[])
}

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

/// The innermost frame's cell `name`.
fn local<'a>(m: &'a Json, name: &str) -> &'a Json {
    let f = arr(m, "frames").last().expect("a frame");
    arr(f, "cells")
        .iter()
        .find(|c| s(c, "name") == name)
        .unwrap_or_else(|| panic!("no local {name}: {}", f.to_text()))
}

fn global<'a>(m: &'a Json, name: &str) -> &'a Json {
    arr(m, "globals")
        .iter()
        .find(|c| s(c, "name") == name)
        .unwrap_or_else(|| panic!("no global {name}"))
}

fn kids(c: &Json) -> &[Json] {
    arr(c, "children")
}

/// The line of `decode_core.cpp` holding `needle`.
fn line_of(src: &str, needle: &str) -> i32 {
    source(src)
        .lines()
        .position(|l| l.contains(needle))
        .map(|i| i as i32 + 1)
        .unwrap_or_else(|| panic!("{needle:?} not in {src}"))
}

const CORE: &str = "crates/engine/tests/data/decode_core.cpp";

#[test]
fn dangling_and_garbage_pointers_unresolved() {
    let d = decode_all("decode_core", CORE);
    let m = d.at(line_of(CORE, "return sum > 0"), "step_line");

    // A pointer to a freed block: today's first resolution pass pointed it
    // at the (hidden, empty) heap entry, so it keeps that id and its link,
    // but is unresolved; the freed block is not shown.
    let gone = local(m, "gone");
    assert_eq!(s(gone, "kind"), "reference");
    assert_eq!(gone.get("unresolved"), Some(&Json::Bool(true)));
    let gone_to = s(gone, "targetAddress").to_string();
    assert_eq!(s(gone, "targetId"), format!("heap-heap-{gone_to}"));
    assert!(arr(m, "heap").iter().all(|h| s(h, "name") != gone_to));
    assert!(arr(m, "links")
        .iter()
        .any(|l| s(l, "fromName") == "gone" && s(l, "toId") == s(gone, "targetId")));

    // A garbage value: no block, nothing read through it, no target id.
    let g = local(m, "garbage");
    assert_eq!(s(g, "displayValue"), "-> 0x12345678");
    assert_eq!(g.get("unresolved"), Some(&Json::Bool(true)));
    assert_eq!(g.get("targetId"), None);
    assert!(!arr(m, "links")
        .iter()
        .any(|l| s(l, "fromName") == "garbage"));

    // An uninitialised pointer is a scalar, not a reference.
    let w = local(m, "wild");
    assert_eq!(s(w, "kind"), "scalar");
    assert_eq!(s(w, "displayValue"), "<UNINITIALIZED>");

    // Only the live blocks are on the heap, each sized by its allocation.
    let heap: Vec<&str> = arr(m, "heap")
        .iter()
        .map(|h| s(h, "displayValue"))
        .collect();
    assert_eq!(heap, ["Pt[2]", "void byte[3]"]);
}

#[test]
fn scalars_render_as_today() {
    let d = decode_all("decode_core", CORE);
    let m = d.at(line_of(CORE, "return sum > 0"), "step_line");
    let dv = |n: &str| s(local(m, n), "displayValue").to_string();
    assert_eq!(dv("c"), "'x'");
    assert_eq!(dv("nul"), "'\\0'");
    assert_eq!(dv("flag"), "true");
    assert_eq!(dv("neg"), "-2");
    // JavaScript's String() of 2^64 - 1 after JSON.parse.
    assert_eq!(dv("big"), "18446744073709552000");
    assert_eq!(dv("half"), "0.5");
    // Enums are integers, typed by the enum's name.
    assert_eq!(dv("col"), "6");
    assert_eq!(s(local(m, "col"), "type"), "Color");
    // rawValue is the old encoding.
    let raw = local(m, "c").get("rawValue").unwrap();
    let a = raw.as_arr().unwrap();
    assert_eq!(a[0].as_str(), Some("C_DATA"));
    assert_eq!(a[2].as_str(), Some("char"));
    assert_eq!(a[3].as_f64(), Some(b'x' as f64));
}

#[test]
fn locals_before_the_prologue_are_unallocated() {
    let d = decode_all("decode_core", CORE);
    // main's first row is its entry, before the frame is allocated.
    let m = &d.mem[0];
    assert_eq!(s(local(m, "c"), "displayValue"), "<UNALLOCATED>");
    // One row later the frame exists but `c` is not yet assigned.
    let m = d.at(line_of(CORE, "char c = 'x';"), "step_line");
    assert_eq!(s(local(m, "nul"), "displayValue"), "<UNINITIALIZED>");
}

#[test]
fn structs_unions_and_arrays() {
    let d = decode_all("decode_core", CORE);
    let m = d.at(line_of(CORE, "return sum > 0"), "step_line");

    // A derived struct: the base class is an `<anon_field>` member.
    let t = local(m, "t");
    assert_eq!(s(t, "kind"), "struct");
    assert_eq!(s(t, "displayValue"), "Tagged");
    let names: Vec<&str> = kids(t).iter().map(|c| s(c, "name")).collect();
    assert_eq!(names, ["<anon_field>", "tag"]);
    let base = &kids(t)[0];
    assert_eq!(s(base, "type"), "Pt");
    let fid = s(arr(m, "frames").last().unwrap(), "id");
    assert_eq!(
        s(&kids(base)[1], "id"),
        format!("stack-{fid}-t--anon_field--y")
    );
    assert_eq!(s(&kids(t)[1], "displayValue"), "'q'");

    // A union: every member at the union's address, in declaration order.
    let b = local(m, "b");
    let names: Vec<&str> = kids(b).iter().map(|c| s(c, "name")).collect();
    assert_eq!(names, ["u", "f"]);
    assert_eq!(s(&kids(b)[0], "address"), s(b, "address"));

    // A two-dimensional global: rows with no address, leaves under them.
    let g = global(m, "grid");
    assert_eq!(s(g, "displayValue"), "array[2][3]");
    assert_eq!(kids(g).len(), 2);
    let row = &kids(g)[1];
    assert_eq!(s(row, "displayValue"), "array[3]");
    assert_eq!(row.get("address"), Some(&Json::Null));
    assert_eq!(s(&kids(row)[2], "id"), "global-globals-grid--1---2-");
    assert_eq!(s(&kids(row)[2], "displayValue"), "6");
    // The row's rawValue is its flat slice of leaf encodings.
    assert_eq!(
        row.get("rawValue").and_then(Json::as_arr).map(|a| a.len()),
        Some(3)
    );

    // Pointers resolve against the final tree: into a 2-D global's leaf, a
    // struct member, a heap element; the string literal stays unresolved.
    let target = |n: &str| s(local(m, n), "targetId").to_string();
    assert_eq!(target("row"), "global-globals-grid--1---0-");
    assert_eq!(target("local"), s(&kids(base)[1], "id"));
    let pts = local(m, "pts");
    let block = format!("heap-heap-{}", s(pts, "targetAddress"));
    assert_eq!(target("pts"), block);
    assert_eq!(target("second"), format!("{block}--1-"));
    let lit = global(m, "lit");
    assert_eq!(lit.get("unresolved"), Some(&Json::Bool(true)));

    // The heap array of structs and the bytes behind a void*.
    let h = arr(m, "heap");
    assert_eq!(s(&kids(&h[0])[1], "displayValue"), "Pt");
    assert_eq!(s(&kids(&kids(&h[0])[1])[0], "displayValue"), "3");
    let vb: Vec<&str> = kids(&h[1]).iter().map(|c| s(c, "displayValue")).collect();
    assert_eq!(vb, ["7", "8", "9"]);
    assert_eq!(s(&kids(&h[1])[0], "type"), "void byte");
}

#[test]
fn heap_interior_pointers_share_the_block() {
    const SRC: &str = "tracer/equivalence/heap_interior.cpp";
    let d = decode_all("heap_interior", SRC);
    let m = d.at(line_of(SRC, "delete b;"), "step_line");
    let a = local(m, "a");
    let block = format!("heap-heap-{}", s(a, "targetAddress"));
    assert_eq!(s(a, "targetId"), block);
    // An interior pointer resolves to the element; one past the end to
    // nothing; the block is sized by its allocation (6 ints).
    assert_eq!(s(local(m, "mid"), "targetId"), format!("{block}--3-"));
    assert_eq!(local(m, "end").get("unresolved"), Some(&Json::Bool(true)));
    let heap = arr(m, "heap");
    assert_eq!(s(&heap[0], "displayValue"), "int[6]");
    assert_eq!(s(&kids(&heap[0])[3], "displayValue"), "40");
}

#[test]
fn string_literals_and_global_arrays() {
    const SRC: &str = "tracer/equivalence/ptr_literals.cpp";
    let d = decode_all("ptr_literals", SRC);
    let m = d.at(line_of(SRC, "*q = 7;"), "step_line");
    // A literal is not expanded and stays unresolved.
    assert_eq!(local(m, "s").get("unresolved"), Some(&Json::Bool(true)));
    assert!(arr(m, "heap").is_empty());
    // The global array (first cell at its address) and an interior element.
    assert_eq!(s(local(m, "p"), "targetId"), "global-globals-gbuf");
    assert_eq!(s(local(m, "q"), "targetId"), "global-globals-garr--1-");
    assert_eq!(s(&kids(global(m, "gbuf"))[0], "displayValue"), "'x'");
    assert_eq!(s(&kids(global(m, "gbuf"))[3], "displayValue"), "'\\0'");
}

#[test]
fn statics_and_return_values() {
    const SRC: &str = "tracer/equivalence/statics_globals.cpp";
    let d = decode_all("statics_globals", SRC);
    // tick()'s return row is on its closing brace.
    let m = d.at(line_of(SRC, "return calls;") + 1, "return");
    assert_eq!(s(global(m, "ratio"), "displayValue"), "0.5");
    let f = arr(m, "frames").last().unwrap();
    let names: Vec<&str> = arr(f, "cells").iter().map(|c| s(c, "name")).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[0].starts_with("calls (static 0x"));
    let ret = &arr(f, "cells")[1];
    assert_eq!(s(ret, "name"), "__return__");
    assert_eq!(s(ret, "address"), "<register>");
    assert_eq!(ret.get("internal"), Some(&Json::Bool(true)));
}

#[test]
fn return_rows_show_the_frame_before_its_epilogue() {
    // `int sq(int x) { return x * x; }` is one step window from its body to
    // its `ret`: the store to `x` is re-emitted as unaddressable at the
    // `ret`, and today's return point still showed `x`.
    const SRC: &str = "tracer/equivalence/loops_returns.cpp";
    let d = decode_all("loops_returns", SRC);
    let i = d.rows.iter().position(|r| r.1 == "return").unwrap();
    let x = local(&d.mem[i], "x");
    assert_eq!(s(x, "displayValue"), "0");
}

fn docker() -> bool {
    std::env::var("CPP_TUTOR_DOCKER").as_deref() == Ok("1")
}

/// An uninitialised local in a cache line that the leaf `f` stores to in
/// the same step window as its `ret`: the recorder re-emits that line after
/// the epilogue made the frame unaddressable, and must keep the popped
/// bytes' validity, so on f's return row `u` is still `<UNINITIALIZED>`
/// (as today) while `a`, `b`, `c` are 3. (`u` is `volatile` so GCC gives
/// it a slot without it being read.)
#[test]
fn return_row_keeps_uninitialised_locals() {
    if !docker() {
        eprintln!("skipped: set CPP_TUTOR_DOCKER=1");
        return;
    }
    use cpp_tutor_cli::record::{record, Lang};
    let src =
        "int f(int x) { int a = x; int b = x; int c = x; volatile int u; return a + b + c; }\n\
               int main() {\n  return f(3);\n}\n";
    let rec = record(src, Lang::Cpp, "").expect("record");
    let d = decode_bytes(
        &std::fs::read(&rec.exe).unwrap(),
        &std::fs::read(&rec.log).unwrap(),
        src,
    );
    let i = d
        .rows
        .iter()
        .position(|r| r.1 == "return")
        .unwrap_or_else(|| panic!("no return row: {:?}", d.rows));
    let m = &d.mem[i];
    assert_eq!(s(local(m, "u"), "displayValue"), "<UNINITIALIZED>");
    for v in ["a", "b", "c"] {
        assert_eq!(s(local(m, v), "displayValue"), "3", "{v}");
    }
}
