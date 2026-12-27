use engine::frames::{frame_keys_at, frames_at, CallSites, FrameWalk};
use engine::program::{LoadError, Program};
use engine::steps::FrameKey;
use engine::{Access, LogRange, Trace, TraceBuilder};
use std::io::Read;
use std::sync::Arc;
use tracelog::{Arch, DirtyLine, LogReader, LogWriter, StepRec};

fn step(i: u64) -> StepRec {
    StepRec {
        ip: 0x4000 + i * 4,
        sp: 0x9000,
        fp: 0x9100,
        line: i as i32,
        ret_reg: 0,
        saved: None,
        flags: 0,
        lines: vec![],
    }
}

#[test]
fn adaptive_seek_matches_naive_after_thinning() {
    let budget = 200 * 1024;
    let mut w = LogWriter::new(Vec::new(), Arch::Amd64, 0, "x").unwrap();
    for i in 0..1536 {
        if i % 29 == 0 {
            w.alloc(0x4000, 8, 3).unwrap();
        }
        if i % 29 == 16 {
            w.free(0x4000, 0).unwrap();
        }
        let mut s = step(i);
        s.lines.push(DirtyLine {
            line_addr: 0x10000 + (i % 5) * 4096,
            data: [i as u8; 64],
            vbits: [(i >> 1) as u8; 64],
        });
        w.step(&s).unwrap();
    }
    let log = w.into_inner();
    let mut b = TraceBuilder::new(LogReader::new(&log).unwrap().header(), &[])
        .with_checkpoint_budget(budget);
    let split = log.len() / 8;
    b.feed(LogRange::new(0, Arc::from(&log[..split]))).unwrap();
    let old = b.snapshot();
    b.feed(LogRange::new(split as u64, Arc::from(&log[split..])))
        .unwrap();
    let trace = b.finish().unwrap();
    let stats = trace.store_stats();
    assert!(stats.checkpoint_spacing > 64);
    assert!(stats.checkpoint_bytes <= budget);
    assert!(stats.max_replay_lines >= 64);
    for t in [&trace, &old] {
        for i in (0..t.len()).rev() {
            let v = t.seek(i);
            assert_eq!(v.allocation_at(0x4000).unwrap().live, i % 29 < 16);
            for k in 0..5 {
                let a = 0x10000 + k * 4096;
                let mut bytes = [0; 64];
                if i < k as usize {
                    assert_eq!(v.read(a, &mut bytes), Access::Unmapped);
                    continue;
                }
                let last = i - (i - k as usize) % 5;
                v.read(a, &mut bytes);
                assert_eq!(bytes, [last as u8; 64]);
                v.read_vbits(a, &mut bytes);
                assert_eq!(bytes, [(last >> 1) as u8; 64]);
            }
        }
    }
}

#[test]
fn allocation_churn_preserves_identity_and_overlap() {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    for k in 0..10000 {
        w.alloc(0x10000 + k * 32, 24, 1).unwrap();
    }
    for i in 0..4096 {
        let a = 0x10000 + i * 32;
        w.free(a, 1).unwrap();
        if i % 2 == 0 {
            w.alloc(a + 8, 16, 3).unwrap();
        }
        w.step(&step(i)).unwrap();
    }
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    assert!(t.store_stats().checkpoint_bytes <= 128 << 20);
    for i in [0, 1, 63, 64, 2047, 4095] {
        let view = t.seek(i);
        let a = 0x10000 + i as u64 * 32;
        if i % 2 == 0 {
            assert!(view.allocation_at(a).is_none());
            assert_eq!(view.allocation_at(a + 8).unwrap().kind, 3);
        } else {
            assert!(!view.allocation_at(a).unwrap().live);
        }
        assert!(view.allocation_at(a + 32).unwrap().live);
    }
}

fn data(name: &str) -> Vec<u8> {
    let f = std::fs::File::open(format!("tests/data/{name}.gz")).unwrap();
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(f)
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

fn check_frames(t: &Trace, p: &Program, batch: &CallSites, stem: &str) {
    let mut sites = CallSites::default();
    let mut replay = t.forward();
    let mut walk = FrameWalk::default();
    let mut before = Vec::new();
    for i in 0..t.len() {
        sites.push(&t.step(i), None, &p.syms);
        assert_eq!(sites.entry(i), batch.entry(i));
        let mem = replay.advance(t).unwrap();
        let keys = frame_keys_at(t, &p.model, &p.syms, &sites, i, mem);
        let full = frames_at(t, &p.model, &p.syms, batch, i, &t.seek(i));
        assert!(
            keys.iter().copied().eq(full.iter().map(FrameKey::from)),
            "{stem} step {i}"
        );
        let (frames, same) = walk.at(t, &p.model, &p.syms, &sites, i, mem);
        assert_eq!(frames, &keys[..], "{stem} step {i}");
        assert_eq!(frames[..same], before[..same], "{stem} step {i}");
        before = frames.to_vec();
    }
    assert!(replay.advance(t).is_none());
}

#[test]
fn frame_keys_match_unwind_at_every_raw_step() {
    let mut count = 0;
    for path in std::fs::read_dir("tests/data").unwrap() {
        let name = path.unwrap().file_name().into_string().unwrap();
        let Some(stem) = name.strip_suffix(".tlog.gz") else {
            continue;
        };
        let log = data(&format!("{stem}.tlog"));
        let exe = data(&format!("{stem}.exe"));
        let p = Program::load(&exe, &log).unwrap();
        let t = p.trace(&log).unwrap();
        let batch = CallSites::build(&t, &p.syms);
        check_frames(&t, &p, &batch, stem);
        count += 1;
    }
    assert!(count >= 14);
}

#[test]
fn missing_pie_base_waits_for_same_64_ips() {
    let exe = data("loops_returns.exe");
    let log = data("loops_returns.tlog");
    let t = Trace::index(&log).unwrap();
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    for i in 0..64 {
        let mut s = step(i);
        s.ip = t.step(i as usize % t.len()).ip;
        w.step(&s).unwrap();
    }
    let log = w.into_inner();
    let short = &log[..log.len() - 1];
    assert_eq!(Program::load(&exe, short).unwrap().bias, t.load_base());
    let mut loader = Program::loader(&exe).unwrap();
    assert!(matches!(
        loader.load(short, false),
        Err(LoadError::NeedMoreIps(1))
    ));
    assert_eq!(loader.load(&log, false).unwrap().bias, t.load_base());
    assert_eq!(
        Program::loader(&exe)
            .unwrap()
            .load(short, true)
            .unwrap()
            .bias,
        t.load_base()
    );
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    let mut s = step(0);
    s.ip = t.step(0).ip;
    w.step(&s).unwrap();
    w.end(0).unwrap();
    assert_eq!(
        Program::load(&exe, &w.into_inner()).unwrap().bias,
        t.load_base()
    );
}

#[test]
fn completed_cut_recording_uses_the_available_pie_sample() {
    let dir = std::env::temp_dir().join(format!("cpp-tutor-e1-pie-{}", std::process::id()));
    let mut bytes = data("loops_returns.tlog");
    assert_eq!(&bytes[8..12], &[128, 128, 128, 32]);
    bytes.splice(8..12, [0]); // missing v1 load base
    bytes.truncate(bytes.len() - 2); // cut before END
    let rec = runner::Recording {
        exe: dir.join("usercode.exe"),
        log: dir.join("run.tlog"),
        dir,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: runner::Limits::legacy(),
        stopped: None,
    };
    std::fs::create_dir(&rec.dir).unwrap();
    std::fs::write(
        rec.dir.join("usercode.cpp"),
        include_str!("../../../tests/equivalence/loops_returns.cpp"),
    )
    .unwrap();
    std::fs::write(&rec.exe, data("loops_returns.exe")).unwrap();
    std::fs::write(&rec.log, bytes).unwrap();
    let result = engine::Session::open(&rec);
    std::fs::remove_dir_all(rec.dir).unwrap();
    assert!(result.unwrap().rows() > 0);
}

/// Saved registers next to values that change, changed themselves, and
/// frames that come back at the same address.
#[test]
#[ignore = "needs Docker"]
fn frames_followed_from_step_to_step_match_a_full_unwind() {
    let own = r#"
        #include <algorithm>
        #include <vector>
        int deep(int n, int &out, int *first) {
            int mine[2] = {n, n + 1};
            if (!first) first = mine;
            out += n;
            first[0]++;
            if (n == 0) return mine[0];
            int a = deep(n - 1, out, first);
            return a + deep(n / 3, mine[1], first);
        }
        int leaf(int x) { return x * 2; }
        void smash(long *saved) {
            long was = saved[0];
            saved[0] = 8;
            int x = leaf(1);
            saved[0] = was;
            x = leaf(x);
        }
        int over(int n) {
            smash((long *)__builtin_frame_address(0));
            return n;
        }
        int main() {
            int total = 0;
            deep(6, total, nullptr);
            std::vector<int> v{3, 1, 2};
            std::sort(v.begin(), v.end(), [](int a, int b) { return leaf(a) < leaf(b); });
            for (int i = 0; i < 3; i++) total += leaf(leaf(i));
            over(10);
            return total;
        }"#;
    let rec = runner::record_compat(own, runner::Lang::Cpp, "").unwrap();
    assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
    let (exe, log) = (
        std::fs::read(&rec.exe).unwrap(),
        std::fs::read(&rec.log).unwrap(),
    );
    let p = Program::load(&exe, &log).unwrap();
    let t = p.trace(&log).unwrap();
    assert!(t.len() > 300, "{}", t.len());
    check_frames(&t, &p, &CallSites::build(&t, &p.syms), "own");
}
