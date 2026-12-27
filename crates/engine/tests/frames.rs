//! Frame unwinding tests against real recordings in `tests/data` (see
//! `regen.sh`; GCC 13 arm64 PIEs mapped at 0x4000000) and a synthetic
//! corrupt FP chain. Live recordings of deep recursion are in
//! `crates/cli/tests/live_engine.rs`.

use engine::dwarf::{seed_segments, DwarfModel, SeedImage};
use engine::frames::{frames_at, frames_at_most, CallSites, Frame, FrameVar, Symbols};
use engine::{MemoryView, Segment, Trace};
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::PathBuf;
use tracelog::{Arch, LogWriter, StepRec};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `tests/data/<file>.gz`, decompressed.
fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{file}.gz"));
    let gz = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    GzDecoder::new(&gz[..])
        .read_to_end(&mut out)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    out
}

/// A recording: its model and symbols at the run's load bias, seed and log.
struct Run {
    m: DwarfModel,
    syms: Symbols,
    seed: SeedImage,
    log: Vec<u8>,
}

impl Run {
    fn new(exe: Vec<u8>, log: Vec<u8>) -> Run {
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

    fn data(name: &str) -> Run {
        Run::new(data(&format!("{name}.exe")), data(&format!("{name}.tlog")))
    }

    fn trace(&self) -> Trace<'_> {
        Trace::index_with_seed(&self.log, &self.seed.segments()).unwrap()
    }

    fn sites(&self, t: &Trace) -> CallSites {
        CallSites::build(t, &self.syms)
    }

    fn frames<'a>(
        &'a self,
        t: &Trace,
        sites: &CallSites,
        i: usize,
        mem: &MemoryView,
    ) -> Vec<Frame<'a>> {
        frames_at(t, &self.m, &self.syms, sites, i, mem).into_vec()
    }
}

fn names(fs: &[Frame]) -> Vec<String> {
    fs.iter().map(|f| f.name.to_string()).collect()
}

fn var_names(f: &Frame) -> Vec<String> {
    f.vars.iter().map(|v| v.label().to_string()).collect()
}

fn ids(fs: &[Frame]) -> Vec<String> {
    fs.iter().map(|f| f.frame_id.to_string()).collect()
}

fn read_i32(mem: &MemoryView, addr: u64) -> i32 {
    let mut b = [0u8; 4];
    mem.read(addr, &mut b);
    i32::from_le_bytes(b)
}

/// Max `stack_to_render` length of a fixture, without a JSON dependency:
/// every point has exactly one `stack_to_render`, and `"frame_id"` (with
/// its quotes) occurs only as a frame's key.
fn fixture_max_stack(rel: &str) -> usize {
    let s = std::fs::read_to_string(repo().join(rel)).unwrap();
    s.split("\"stack_to_render\"")
        .skip(1)
        .map(|chunk| chunk.matches("\"frame_id\"").count())
        .max()
        .unwrap()
}

/// Consecutive steps' frame-id lists are equal, or differ by one push or
/// one pop at the top: prologue and epilogue steps keep the frame's id.
fn assert_continuous(r: &Run) {
    let t = r.trace();
    let sites = r.sites(&t);
    let mut prev: Option<Vec<String>> = None;
    for i in 0..t.len() {
        let fs = r.frames(&t, &sites, i, &t.seek(i));
        assert_eq!(fs[0].name, "main", "step {i}: {:?}", names(&fs));
        for (d, f) in fs.iter().enumerate() {
            assert_eq!(f.depth as usize, d);
        }
        let cur = ids(&fs);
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
fn sq_frame_has_param_x() {
    let r = Run::data("loops_returns");
    let t = r.trace();
    let sites = r.sites(&t);
    let mut xs = Vec::new();
    let mut seen = 0;
    for i in 0..t.len() {
        let s = t.step(i);
        if s.line != 2 {
            continue;
        }
        seen += 1;
        let mem = t.seek(i);
        let fs = r.frames(&t, &sites, i, &mem);
        assert_eq!(names(&fs), ["main", "sq(int)"], "step {i}");
        let (main, sq) = (&fs[0], &fs[1]);
        assert_eq!((main.depth, sq.depth), (0, 1));
        // sq is a leaf: x29 stays main's, so today's id is main's FP at depth 1.
        assert_eq!(sq.fp, main.fp, "step {i}");
        assert_eq!(sq.frame_id.to_string(), format!("0x{:X}_1", main.fp));
        assert_eq!(main.frame_id.to_string(), format!("0x{:X}_0", main.fp));
        assert!((7..=9).contains(&main.line), "caller line {}", main.line);
        assert_eq!(sq.line, 2);
        assert_eq!(var_names(main), ["s", "a", "b", "c"], "step {i}");
        assert_eq!(var_names(sq), ["x"], "step {i}");
        let x = sq.vars[0].addr.expect("x has an address");
        if s.flags & 2 != 0 {
            // the ret step: x is stored by now
            xs.push((main.line, read_i32(&mem, x)));
        }
    }
    assert!(seen >= 6, "only {seen} steps on sq's line");
    assert_eq!(xs, [(7, 0), (8, 1), (9, 2)]);
}

#[test]
fn locals_innermost_block_first() {
    // Today's order: the for-scope's `i` before main's own locals.
    let r = Run::data("loops_returns");
    let t = r.trace();
    let sites = r.sites(&t);
    let i = (0..t.len())
        .find(|&i| {
            t.step(i).line == 6 && {
                let fs = r.frames(&t, &sites, i, &t.seek(i));
                fs[0].vars.len() == 5
            }
        })
        .expect("a step inside the for scope");
    let fs = r.frames(&t, &sites, i, &t.seek(i));
    assert_eq!(var_names(&fs[0]), ["i", "s", "a", "b", "c"]);
}

#[test]
fn range_for_artificials_are_kept() {
    // Today's traces show `__for_range`/`__for_begin`/`__for_end` (and `this`).
    let r = Run::data("dwarf_types");
    let t = r.trace();
    let sites = r.sites(&t);
    let found = (0..t.len()).any(|i| {
        if t.step(i).line != 14 {
            return false;
        }
        let fs = r.frames(&t, &sites, i, &t.seek(i));
        assert_eq!(fs.len(), 2, "step {i}: {:?}", names(&fs));
        assert_eq!(fs[1].name, "total(std::vector<int, std::allocator<int> >)");
        var_names(&fs[1]) == ["x", "__for_range", "__for_begin", "__for_end", "v", "t"]
    });
    assert!(found, "no step with the loop variable in scope");
}

#[test]
fn statics_are_labelled_with_their_address() {
    // Valgrind's labels for this program: `label (static 0x4020018)` in main
    // and `calls (static 0x4020028)` in tick(), after the frame's locals.
    let r = Run::data("statics_globals");
    let t = r.trace();
    let sites = r.sites(&t);
    let i = (0..t.len())
        .find(|&i| t.step(i).line == 12)
        .expect("a step in tick");
    let fs = r.frames(&t, &sites, i, &t.seek(i));
    assert_eq!(names(&fs), ["main", "tick()"]);
    assert_eq!(var_names(&fs[0]), ["label (static 0x4020018)"]);
    assert_eq!(var_names(&fs[1]), ["calls (static 0x4020028)"]);
    assert_eq!(fs[1].vars[0].name, "calls");
    assert!(fs[1].vars[0].var.is_static);
}

#[test]
fn fib_frames_continuous_through_prologues() {
    let r = Run::data("fib");
    assert_continuous(&r);
    assert_continuous(&Run::data("loops_returns"));
    assert_continuous(&Run::data("statics_globals"));
}

#[test]
fn fib_caller_frames_and_params() {
    let r = Run::data("fib");
    let t = r.trace();
    let sites = r.sites(&t);
    // Every step inside fib: main called it from line 6, each inner fib from
    // line 3, and each frame's n is one less than its caller's (first call).
    let mut deepest = 0;
    for i in 0..t.len() {
        let mem = t.seek(i);
        let fs = r.frames(&t, &sites, i, &mem);
        deepest = deepest.max(fs.len());
        for (d, f) in fs.iter().enumerate().skip(1) {
            assert_eq!(f.name, "fib(int)", "step {i}");
            assert_eq!(var_names(f), ["n"]);
            if d + 1 < fs.len() {
                assert_eq!(f.line, 3, "step {i} depth {d}");
            }
        }
        if fs.len() > 1 {
            assert_eq!(fs[0].line, 6, "step {i}");
            assert_eq!(var_names(&fs[0]), ["r"]);
        }
        // Callee frames sit below their callers; caller frames are at their
        // call site, so their n is stored (the innermost may be mid-prologue).
        for w in fs[1..].windows(2) {
            let (a, b) = (&w[0], &w[1]);
            assert!(b.fp < a.fp, "step {i}: callee fp above caller");
            if t.step(i).line == 1 && std::ptr::eq(b, fs.last().unwrap()) {
                continue;
            }
            let na = read_i32(&mem, a.vars[0].addr.unwrap());
            let nb = read_i32(&mem, b.vars[0].addr.unwrap());
            assert!(nb == na - 1 || nb == na - 2, "step {i}: n {na} -> {nb}");
        }
    }
    assert_eq!(
        deepest,
        fixture_max_stack("tests/fixtures/recursion/fib.json")
    );
}

/// The entry step by the original linear walk: back while in the CFI range
/// of `step`'s ip, until `ip == lo`.
fn entry_by_walk(t: &Trace, syms: &Symbols, step: usize) -> Option<usize> {
    let (lo, hi) = syms.cfi_range(t.step(step).ip)?;
    let mut j = step;
    loop {
        let ip = t.step(j).ip;
        if !(lo..hi).contains(&ip) {
            return None;
        }
        if ip == lo {
            return Some(j);
        }
        j = j.checked_sub(1)?;
    }
}

#[test]
fn call_sites_table_matches_linear_walk() {
    for name in ["fib", "loops_returns"] {
        let r = Run::data(name);
        let t = r.trace();
        let sites = CallSites::build(&t, &r.syms);
        let mut some = 0;
        for i in 0..t.len() {
            let want = entry_by_walk(&t, &r.syms, i);
            assert_eq!(sites.entry(i), want, "{name} step {i}");
            some += want.is_some() as usize;
        }
        assert!(
            some > t.len() / 2,
            "{name}: only {some} steps have an entry"
        );
    }
}

/// Every field, so that a new one cannot be left out.
fn assert_same_frame(got: &Frame, want: &Frame, at: &str) {
    let Frame {
        func,
        name,
        line,
        pc,
        fp,
        sp,
        cfa,
        depth,
        frame_id,
        progress,
        vars,
    } = got;
    assert_eq!(
        (func, name, line, pc, fp, sp, cfa, depth, frame_id, progress),
        (
            &want.func,
            &want.name,
            &want.line,
            &want.pc,
            &want.fp,
            &want.sp,
            &want.cfa,
            &want.depth,
            &want.frame_id,
            &want.progress
        ),
        "{at}"
    );
    assert_eq!(vars.len(), want.vars.len(), "{at}");
    for (FrameVar { name, var, addr }, w) in vars.iter().zip(&want.vars) {
        assert_eq!((name, addr), (&w.name, &w.addr), "{at}");
        assert!(std::ptr::eq(*var, w.var), "{at}: {name}");
    }
}

#[test]
fn the_innermost_frames_equal_the_whole_stacks_last() {
    let (mut recordings, mut deepest) = (0, 0);
    for entry in std::fs::read_dir("tests/data").unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        let Some(name) = file.strip_suffix(".tlog.gz") else {
            continue;
        };
        recordings += 1;
        let r = Run::data(name);
        let t = r.trace();
        let sites = r.sites(&t);
        for i in 0..t.len() {
            let mem = t.seek(i);
            let all = r.frames(&t, &sites, i, &mem);
            let depth = all.len();
            deepest = deepest.max(depth);
            for n in [0, 1, 2, 3, depth] {
                if n > depth {
                    continue;
                }
                let at = format!("{name} step {i}: {n} of {depth}");
                let got = frames_at_most(&t, &r.m, &r.syms, &sites, i, &mem, n, depth);
                assert_eq!(got.len(), n, "{at}");
                for (g, w) in got.iter().zip(&all[depth - n..]) {
                    assert_same_frame(g, w, &at);
                }
            }
        }
    }
    assert!(recordings >= 13, "only {recordings} recordings");
    // Otherwise three frames are always the whole stack.
    assert!(deepest > 3, "no stack is deeper than {deepest}");
}

#[test]
fn corrupt_fp_stops() {
    // A real fib body step's registers, replayed on a synthetic stack whose
    // frame records loop: [F] = F, and F -> G -> F.
    let r = Run::data("fib");
    let t = r.trace();
    let body = (0..t.len())
        .map(|i| t.step(i))
        .find(|s| s.line == 2)
        .expect("a step on fib's line 2");
    let (f, g) = (0x1000_0000u64, 0x1000_0100u64);
    let sp = f - (body.fp - body.sp);
    let ra = body.ip + 4; // a return address inside fib's body
    for (name, words) in [
        ("self loop", vec![(f, f), (f + 8, ra)]),
        ("two-cycle", vec![(f, g), (f + 8, ra), (g, f), (g + 8, ra)]),
        ("zero ra", vec![(f, g), (f + 8, 0)]),
    ] {
        let mut stack = vec![0u8; 0x400];
        for (a, v) in words {
            let o = (a - f) as usize;
            stack[o..o + 8].copy_from_slice(&v.to_le_bytes());
        }
        let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0x400_0000, "/tmp/a.out").unwrap();
        w.step(&StepRec {
            ip: body.ip,
            sp,
            fp: f,
            line: 2,
            ret_reg: 0,
            saved: None,
            flags: 0,
            lines: vec![],
        })
        .unwrap();
        let log = w.into_inner();
        let seg = [Segment {
            addr: f,
            bytes: &stack,
        }];
        let tt = Trace::index_with_seed(&log, &seg).unwrap();
        let sites = CallSites::build(&tt, &r.syms);
        let fs = frames_at(&tt, &r.m, &r.syms, &sites, 0, &tt.seek(0));
        assert!(!fs.is_empty() && fs.len() <= 2, "{name}: {:?}", names(&fs));
        assert_eq!(fs.last().unwrap().name, "fib(int)", "{name}");
    }
}
