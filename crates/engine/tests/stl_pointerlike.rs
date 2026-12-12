//! Pointer-likes (`viz/stl/iterator.ts` and the smart pointers of
//! `viz/stl/structLike.ts`) against a real recording of
//! `tests/data/pointerlike.cpp` (see `regen.sh`). The same program traced
//! by today's pipeline (the GCC 13 tracer image, exported through
//! `exportVisual.test.ts`) and compared with the engine by the gate is
//! STEP-CLASSIFIED (S5, S5m) with no other difference: every expectation
//! here is what today's pipeline shows.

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

const SRC: &str = "crates/engine/tests/data/pointerlike.cpp";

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

fn decode() -> Decoded {
    let (exe, log) = (data("pointerlike.exe"), data("pointerlike.tlog"));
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

fn child<'a>(c: &'a Json, name: &str) -> &'a Json {
    arr(c, "children")
        .iter()
        .find(|k| s(k, "name") == name)
        .unwrap_or_else(|| panic!("no child {name}: {}", c.to_text()))
}

/// The last row before `main` returns: everything is built.
fn full(d: &Decoded) -> &Json {
    d.at(line_of("return *it"), "step_line")
}

/// (kind, containerKind, note, displayValue, targetAddress, targetId,
/// unresolved, has children) of a cell.
fn shape(c: &Json) -> (String, String, String, String, String, String, String, bool) {
    let o = |k: &str| c.get(k).map(Json::to_text).unwrap_or_default();
    (
        s(c, "kind").into(),
        s(c, "containerKind").into(),
        s(c, "note").into(),
        s(c, "displayValue").into(),
        s(c, "targetAddress").into(),
        s(c, "targetId").into(),
        o("unresolved"),
        c.get("children").is_some(),
    )
}

fn has_link(m: &Json, from: &str, to: &str) -> bool {
    arr(m, "links")
        .iter()
        .any(|l| s(l, "fromId") == from && s(l, "toId") == to)
}

#[test]
fn contiguous_iterators_are_references_to_the_element_cell() {
    let d = decode();
    let m = full(&d);
    for (it, owner, elem) in [
        ("it", "v", "[1]"),
        ("dit", "dq", "[2]"),
        ("sit", "s", "[0]"),
    ] {
        let c = local(m, it);
        let e = child(local(m, owner), elem);
        let addr = s(e, "address");
        assert_eq!(
            shape(c),
            (
                "reference".into(),
                "iterator".into(),
                "iterator".into(),
                format!("iter -> {addr}"),
                addr.into(),
                s(e, "id").into(),
                "false".into(),
                false,
            ),
            "{it}"
        );
        assert!(has_link(m, s(c, "id"), s(e, "id")), "{it}: no link");
    }
}

#[test]
fn unique_ptr_owns_its_heap_block_and_a_null_one_stays_a_struct() {
    let d = decode();
    let m = full(&d);
    let up = local(m, "up");
    let t = s(up, "targetAddress");
    assert_eq!(
        shape(up),
        (
            "reference".into(),
            "unique_ptr".into(),
            "owns".into(),
            format!("unique_ptr -> {t}"),
            t.into(),
            format!("heap-heap-{t}"),
            "false".into(),
            false,
        )
    );
    // `ptr === "0x0"`: no reference, so the generic struct.
    let none = local(m, "none");
    assert_eq!(s(none, "kind"), "struct");
    assert!(none.get("containerKind").is_none());
    assert!(none.get("children").is_some());
}

#[test]
fn shared_and_weak_ptrs_point_at_the_managed_object() {
    let d = decode();
    let m = full(&d);
    let sp = local(m, "sp");
    let wp = local(m, "wp");
    let t = s(sp, "targetAddress");
    // `make_shared`: the int sits inside the control block, so the target
    // is an element of that block's heap root (and `_M_use_count` is not
    // in the struct: the note falls back to `shared_ptr`).
    let in_block = s(sp, "targetId");
    assert!(in_block.starts_with("heap-heap-0x"), "{in_block}");
    assert_eq!(
        shape(sp),
        (
            "reference".into(),
            "shared_ptr".into(),
            "shared_ptr".into(),
            format!("shared_ptr -> {t}"),
            t.into(),
            in_block.into(),
            "false".into(),
            false,
        )
    );
    assert_eq!(
        shape(wp),
        (
            "reference".into(),
            "weak_ptr".into(),
            "weak (non-owning)".into(),
            format!("weak_ptr -> {t}"),
            t.into(),
            in_block.into(),
            "false".into(),
            false,
        )
    );
    let (sp2, sp3) = (local(m, "sp2"), local(m, "sp3"));
    let t2 = s(sp2, "targetAddress");
    assert_eq!(s(sp2, "targetId"), format!("heap-heap-{t2}"));
    assert_eq!(shape(sp3), {
        let mut x = shape(sp2);
        x.3 = format!("shared_ptr -> {t2}");
        x
    });
    assert_eq!(s(sp2, "note"), "shared_ptr");
}

/// After the destructors, every target is freed. Today's first
/// `resolveReferences` pass ran on the smart pointer's *struct* (its
/// `_M_ptr` member got the freed block's id), and the decoder made a new
/// reference cell without it: so `sp2`, whose target is a freed block's
/// base, is unresolved with no `targetId` and no link.
#[test]
fn a_pointer_like_to_a_freed_block_has_no_first_pass_target_id() {
    let d = decode();
    // main's `return` row, on its closing brace.
    let m = d.at(line_of("return *it") + 1, "return");
    for name in ["it", "sp", "sp2", "sp3", "wp"] {
        let c = local(m, name);
        assert_eq!(s(c, "kind"), "reference", "{name}");
        assert_eq!(
            c.get("unresolved").map(Json::to_text).as_deref(),
            Some("true")
        );
        assert!(c.get("targetId").is_none(), "{name}: {}", c.to_text());
        assert!(
            !arr(m, "links").iter().any(|l| s(l, "fromId") == s(c, "id")),
            "{name}"
        );
    }
    // A raw pointer member still keeps it (the deque's freed map).
    assert!(arr(m, "links")
        .iter()
        .any(|l| s(l, "fromId").ends_with("_M_map")));
}

/// A block-scope `static` with `DW_AT_external` (an inline function's, and
/// libstdc++'s `_Sp_make_shared_tag::_S_ti()::__tag`) is a global, as
/// Valgrind's `parse_var_DIE` puts it at level 0.
#[test]
fn external_block_statics_are_globals() {
    let d = decode();
    let m = full(&d);
    let names: Vec<&str> = arr(m, "globals").iter().map(|g| s(g, "name")).collect();
    assert_eq!(names, ["hits", "__tag"]);
    let hits = &arr(m, "globals")[0];
    assert_eq!(s(hits, "displayValue"), "2");
    // and never a local of `bump`
    for (i, mem) in d.mem.iter().enumerate() {
        for f in arr(mem, "frames") {
            assert!(
                !arr(f, "cells")
                    .iter()
                    .any(|c| s(c, "name").starts_with("hits")),
                "row {i}"
            );
        }
    }
}
