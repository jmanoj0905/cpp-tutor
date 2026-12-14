//! Engine checks on live recordings (they record with the recorder image, so
//! they are ignored unless run with `CPP_TUTOR_DOCKER=1` and `--ignored`;
//! see `crates/README.md`). They live here, not in `crates/engine/tests`,
//! because recording is the CLI's job: the engine does not depend on it.

use cpp_tutor_cli::jsonv::{self, Json};
use cpp_tutor_cli::record::{record, Lang};
use engine::decode::{Inputs, StepDecoder};
use engine::dwarf::{seed_segments, DwarfModel, SeedImage};
use engine::frames::{frames_at, CallSites, Frame, Symbols};
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::build_steps_for_trace;
use engine::Trace;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn require_docker() {
    assert_eq!(
        std::env::var("CPP_TUTOR_DOCKER").as_deref(),
        Ok("1"),
        "set CPP_TUTOR_DOCKER=1 to run the Docker tests"
    );
}

/// A live recording: its model and symbols at the run's load bias.
struct Run {
    m: DwarfModel,
    syms: Symbols,
    seed: SeedImage,
    log: Vec<u8>,
}

impl Run {
    fn record(src: &str) -> Run {
        let rec = record(src, Lang::Cpp, "").expect("record");
        assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
        let exe = std::fs::read(&rec.exe).unwrap();
        let log = std::fs::read(&rec.log).unwrap();
        let mut m = DwarfModel::load(&exe).unwrap();
        let (base, ips): (u64, Vec<u64>) = {
            let t = Trace::index(&log).unwrap();
            (
                t.load_base(),
                (0..t.len().min(64)).map(|i| t.step(i).ip).collect(),
            )
        };
        let bias = m.resolve_load_bias(base, &ips).expect("load bias");
        m.set_load_bias(bias);
        let syms = Symbols::load(&exe, bias).unwrap();
        let seed = seed_segments(&exe, bias).unwrap();
        Run { m, syms, seed, log }
    }

    fn trace(&self) -> Trace<'_> {
        Trace::index_with_seed(&self.log, &self.seed.segments()).unwrap()
    }

    /// Every raw step's frames.
    fn all_frames(&self) -> Vec<Vec<Frame<'_>>> {
        let t = self.trace();
        let sites = CallSites::build(&t, &self.syms);
        (0..t.len())
            .map(|i| frames_at(&t, &self.m, &self.syms, &sites, i, &t.seek(i)).into_vec())
            .collect()
    }
}

/// Max `stack_to_render` length of a fixture: every point has exactly one
/// `stack_to_render`, and `"frame_id"` occurs only as a frame's key.
fn fixture_max_stack(rel: &str) -> usize {
    let s = std::fs::read_to_string(repo().join(rel)).unwrap();
    s.split("\"stack_to_render\"")
        .skip(1)
        .map(|chunk| chunk.matches("\"frame_id\"").count())
        .max()
        .unwrap()
}

/// Every step's stack starts at `main`, and consecutive stacks differ by
/// at most one push or pop (no loop on a corrupt FP chain).
fn assert_continuous(all: &[Vec<Frame>]) {
    let mut prev: Option<Vec<String>> = None;
    for (i, fs) in all.iter().enumerate() {
        assert_eq!(fs[0].name, "main", "step {i}");
        for (d, f) in fs.iter().enumerate() {
            assert_eq!(f.depth as usize, d);
        }
        let cur: Vec<String> = fs.iter().map(|f| f.frame_id.to_string()).collect();
        if let Some(p) = prev {
            let ok = p == cur
                || (cur.len() == p.len() + 1 && cur[..p.len()] == p[..])
                || (p.len() == cur.len() + 1 && p[..cur.len()] == cur[..]);
            assert!(ok, "step {i}: {p:?} -> {cur:?}");
        }
        prev = Some(cur);
    }
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn deep_recursion_unwinds_to_main() {
    require_docker();
    let fib =
        std::fs::read_to_string(repo().join("frontend/tests/fixtures/recursion/fib.cpp")).unwrap();
    let r = Run::record(&fib);
    let depth = r.all_frames().iter().map(Vec::len).max().unwrap();
    assert_eq!(
        depth,
        fixture_max_stack("frontend/tests/fixtures/recursion/fib.json")
    );
    // 150 nested calls: main plus down(150)..down(0).
    let deep = "int down(int n) {\n  if (n == 0) return 0;\n  return down(n - 1) + 1;\n}\n\
                int main() {\n  return down(150) == 150 ? 0 : 1;\n}\n";
    let r = Run::record(deep);
    let all = r.all_frames();
    assert_eq!(all.iter().map(Vec::len).max().unwrap(), 152);
    assert_continuous(&all);
}

fn arr<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_arr).unwrap_or(&[])
}

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

/// An uninitialised local in a cache line that the leaf `f` stores to in
/// the same step window as its `ret`: the recorder re-emits that line after
/// the epilogue made the frame unaddressable, and must keep the popped
/// bytes' validity, so on f's return row `u` is still `<UNINITIALIZED>`
/// (as today) while `a`, `b`, `c` are 3. (`u` is `volatile` so GCC gives
/// it a slot without it being read.)
#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn return_row_keeps_uninitialised_locals() {
    require_docker();
    let src =
        "int f(int x) { int a = x; int b = x; int c = x; volatile int u; return a + b + c; }\n\
               int main() {\n  return f(3);\n}\n";
    let rec = record(src, Lang::Cpp, "").expect("record");
    let (exe, log) = (
        std::fs::read(&rec.exe).unwrap(),
        std::fs::read(&rec.log).unwrap(),
    );
    let prog = Program::load(&exe, &log).unwrap();
    let trace = prog.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &prog.syms);
    let seq = build_steps_for_trace(&trace, &prog.model, &prog.syms, src, |_| 0);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let i = (0..seq.rows.len())
        .position(|i| seq.event_name(i) == "return")
        .expect("a return row");
    let mut arena = CellArena::default();
    let m = StepDecoder::default().decode_step(inp, &seq, i, &mut arena);
    let mut w = JsonWriter::new();
    write_memory_json(&m, &mut w);
    let m = jsonv::parse(w.as_str()).unwrap();
    let f = arr(&m, "frames").last().expect("a frame");
    let local = |name: &str| {
        arr(f, "cells")
            .iter()
            .find(|c| s(c, "name") == name)
            .unwrap_or_else(|| panic!("no local {name}: {}", f.to_text()))
    };
    assert_eq!(s(local("u"), "displayValue"), "<UNINITIALIZED>");
    for v in ["a", "b", "c"] {
        assert_eq!(s(local(v), "displayValue"), "3", "{v}");
    }
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn function_local_static_retains_scope_across_loop_calls() {
    require_docker();
    // Regression from the last web release. Exercise the desktop session
    // rather than inspecting the C++ program's final output alone.
    let code = r#"#include <cstdio>
int tick() {
  static int calls = 0;
  ++calls;
  return calls;
}
int main() {
  int sum = 0;
  for (int i = 0; i < 3; ++i) {
    sum += tick();
  }
  printf("%d\n", sum);
  return 0;
}
"#;
    let rec = record(code, Lang::Cpp, "").unwrap();
    let session = engine::Session::open(&rec).unwrap();
    assert_eq!(session.stdout_at(session.rows() - 1), "6\n");
    let mut arena = CellArena::default();
    let mut values = Vec::new();
    for i in 0..session.rows() {
        let mem = session.model_at(i, &mut arena);
        for frame in &mem.frames {
            for cell in mem.cells.cells(frame.cells) {
                if mem.cells.get(cell.name).starts_with("calls (static ") {
                    assert!(mem.cells.get(frame.name).starts_with("tick"));
                    values.push(mem.cells.get(cell.display_value).to_owned());
                }
            }
        }
        arena = mem.into_arena();
    }
    values.dedup();
    assert!(
        values.ends_with(&["1".into(), "2".into(), "3".into()]),
        "{values:?}"
    );
}
