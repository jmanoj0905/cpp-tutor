use engine::{Access, Event, Init, Segment, Trace, CHECKPOINT_EVERY};
use std::collections::HashMap;
use tracelog::{Arch, DirtyLine, LogWriter, StepRec};

/// xorshift64*: deterministic randomness without a dev-dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn step(n: u64, lines: Vec<DirtyLine>) -> StepRec {
    StepRec {
        ip: 0x40_0000 + n * 4,
        sp: 0x7fff_0000 - n,
        fp: 0x7fff_0100 - n,
        line: n as i32 + 1,
        ret_reg: n * 7,
        saved: None,
        flags: (n % 4) as u8 & 3,
        lines,
    }
}

fn writer() -> LogWriter<Vec<u8>> {
    LogWriter::new(Vec::new(), Arch::Arm64, 0, "/tmp/a.out").unwrap()
}

// ---- naive full replay: one HashMap entry per byte ever touched ----

#[derive(Clone, Copy)]
struct Byte {
    data: u8,
    vbit: u8,
    mapped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NaiveAlloc {
    base: u64,
    size: u64,
    kind: u8,
    live: bool,
}

#[derive(Default)]
struct Naive {
    bytes: HashMap<u64, Byte>,
    allocs: Vec<NaiveAlloc>,
}

enum Op {
    Line(DirtyLine),
    Alloc(u64, u64, u8),
    Free(u64),
}

impl Naive {
    fn apply(&mut self, op: &Op) {
        match op {
            Op::Line(l) => {
                for k in 0..64 {
                    self.bytes.insert(
                        l.line_addr + k as u64,
                        Byte {
                            data: l.data[k],
                            vbit: l.vbits[k],
                            mapped: true,
                        },
                    );
                }
                // a shared dirty line never re-maps bytes of a freed block
                for x in self.allocs.iter().filter(|x| !x.live) {
                    for b in x.base.max(l.line_addr)..(x.base + x.size).min(l.line_addr + 64) {
                        self.bytes.get_mut(&b).unwrap().mapped = false;
                    }
                }
            }
            Op::Alloc(a, n, kind) => {
                self.allocs
                    .retain(|x| x.base + x.size.max(1) <= *a || *a + (*n).max(1) <= x.base);
                self.allocs.push(NaiveAlloc {
                    base: *a,
                    size: *n,
                    kind: *kind,
                    live: true,
                });
                for b in *a..*a + *n {
                    let e = self.bytes.entry(b).or_insert(Byte {
                        data: 0,
                        vbit: 0,
                        mapped: true,
                    });
                    e.vbit = 0;
                    e.mapped = true;
                }
            }
            Op::Free(a) => {
                if let Some(x) = self.allocs.iter_mut().find(|x| x.base == *a && x.live) {
                    x.live = false;
                    for b in x.base..x.base + x.size {
                        if let Some(e) = self.bytes.get_mut(&b) {
                            e.mapped = false;
                        }
                    }
                }
            }
        }
    }
    fn byte(&self, a: u64) -> Byte {
        self.bytes.get(&a).copied().unwrap_or(Byte {
            data: 0,
            vbit: 0,
            mapped: false,
        })
    }
}

const STACK: u64 = 0x7ffe_0000; // 4 pages of "stack"
const HEAP: u64 = 0x5000_0000; // 4 pages of "heap"
const REGION: u64 = 4 * 4096;

fn random_line(r: &mut Rng, base: u64) -> DirtyLine {
    let addr = base + r.below(REGION / 64) * 64;
    let mut data = [0u8; 64];
    let mut vbits = [0u8; 64];
    for k in 0..64 {
        data[k] = r.next() as u8;
        vbits[k] = match r.below(8) {
            0 => 0x00,
            1 => 0x0f,
            _ => 0xff,
        };
    }
    DirtyLine {
        line_addr: addr,
        data,
        vbits,
    }
}

#[test]
fn seek_equals_naive_replay() {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut w = writer();
    // per-step ops, events first then lines (recorder order)
    let mut per_step: Vec<Vec<Op>> = Vec::new();
    let mut live: Vec<(u64, u64)> = Vec::new();
    let mut next_heap = HEAP;
    for n in 0..1000u64 {
        let mut ops = Vec::new();
        // occasional heap events before the step
        if r.below(10) == 0 && next_heap + 256 <= HEAP + REGION {
            let size = 1 + r.below(200);
            w.alloc(next_heap, size, 0).unwrap();
            ops.push(Op::Alloc(next_heap, size, 0));
            live.push((next_heap, size));
            next_heap += 256;
        }
        if r.below(15) == 0 && !live.is_empty() {
            let (a, _) = live.remove(r.below(live.len() as u64) as usize);
            w.free(a, 0).unwrap();
            ops.push(Op::Free(a));
        }
        if r.below(20) == 0 {
            w.stdout(1, b"x").unwrap();
        }
        let mut lines = Vec::new();
        for _ in 0..r.below(6) {
            lines.push(random_line(&mut r, STACK));
        }
        if r.below(3) == 0 {
            lines.push(random_line(&mut r, HEAP));
        }
        w.step(&step(n, lines.clone())).unwrap();
        ops.extend(lines.into_iter().map(Op::Line));
        per_step.push(ops);
    }
    w.end(0).unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    assert_eq!(t.len(), 1000);
    assert!(!t.truncated());
    assert_eq!(t.exit_code(), Some(0));

    let mut picks: Vec<usize> = (0..50).map(|_| r.below(1000) as usize).collect();
    picks.extend([0, 63, 64, 65, 999]);
    for &i in &picks {
        let mut naive = Naive::default();
        for ops in &per_step[..=i] {
            for op in ops {
                naive.apply(op);
            }
        }
        let s = t.step(i);
        assert_eq!(
            (s.ip, s.line, s.ret_reg),
            (0x40_0000 + i as u64 * 4, i as i32 + 1, i as u64 * 7)
        );
        let view = t.seek(i);
        for base in [STACK, HEAP] {
            let mut out = vec![0u8; REGION as usize];
            let mut vb = vec![0u8; REGION as usize];
            view.read(base, &mut out);
            view.read_vbits(base, &mut vb);
            for k in 0..REGION {
                let a = base + k;
                let e = naive.byte(a);
                let (want_d, want_v) = if e.mapped { (e.data, e.vbit) } else { (0, 0) };
                assert_eq!(out[k as usize], want_d, "data step {i} addr {a:#x}");
                assert_eq!(vb[k as usize], want_v, "vbits step {i} addr {a:#x}");
                let mut one = [0u8; 1];
                let want = if !e.mapped {
                    Access::Unmapped
                } else if e.vbit == 0xff {
                    Access::Ok
                } else if e.vbit == 0 {
                    Access::Uninit
                } else {
                    Access::PartialUninit
                };
                assert_eq!(view.read(a, &mut one), want, "access step {i} addr {a:#x}");
            }
        }
        for x in &naive.allocs {
            let got = view.allocation_at(x.base + x.size / 2).expect("allocation");
            assert_eq!(
                (got.base, got.size, got.kind, got.live),
                (x.base, x.size, x.kind, x.live),
                "allocation step {i}"
            );
        }
    }
}

#[test]
fn allocation_state_tracks_free_and_realloc() {
    let a = HEAP;
    let b = HEAP + 0x1000;
    let mut w = writer();
    w.step(&step(0, vec![])).unwrap();
    w.alloc(a, 40, 0).unwrap(); // malloc(40)
    w.step(&step(1, vec![])).unwrap();
    // realloc(a, 100): recorder emits FREE(old, 0) then ALLOC(new, kind 3),
    // and the copied bytes come back as dirty lines on the next step.
    w.free(a, 0).unwrap();
    w.alloc(b, 100, 3).unwrap();
    let mut data = [0u8; 64];
    data[..8].copy_from_slice(&42u64.to_le_bytes());
    let mut vbits = [0u8; 64];
    vbits[..40].fill(0xff);
    w.step(&step(
        2,
        vec![DirtyLine {
            line_addr: b,
            data,
            vbits,
        }],
    ))
    .unwrap();
    w.free(b, 0).unwrap();
    w.step(&step(3, vec![])).unwrap();
    w.end(0).unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    assert_eq!(t.len(), 4);
    assert_eq!(t.dirty_lines(2), &[b]);
    assert_eq!(t.allocations_between(1, 2).count(), 2);
    assert_eq!(t.allocations_between(2, 2).count(), 0);

    let v0 = t.seek(0);
    assert!(v0.allocation_at(a).is_none());

    let v1 = t.seek(1);
    let al = v1.allocation_at(a + 10).unwrap();
    assert_eq!((al.base, al.size, al.kind, al.live), (a, 40, 0, true));
    let mut buf = [0u8; 8];
    assert_eq!(v1.read(a, &mut buf), Access::Uninit); // fresh malloc
    assert_eq!(v1.vbits(a, 40), Init::Undefined);
    assert!(v1.allocation_at(a + 40).is_none());

    let v2 = t.seek(2);
    let old = v2.allocation_at(a).unwrap();
    assert!(!old.live, "old block is dead after realloc");
    assert_eq!(v2.read(a, &mut buf), Access::Unmapped);
    let new = v2.allocation_at(b + 99).unwrap();
    assert_eq!((new.base, new.size, new.kind, new.live), (b, 100, 3, true));
    assert_eq!(v2.read(b, &mut buf), Access::Ok);
    assert_eq!(u64::from_le_bytes(buf), 42);
    assert_eq!(v2.vbits(b, 40), Init::Defined);
    assert_eq!(v2.vbits(b, 100), Init::Partial);
    assert_eq!(v2.read(b + 64, &mut buf), Access::Uninit); // in block, page-less tail

    let v3 = t.seek(3);
    let gone = v3.allocation_at(b).unwrap();
    assert!(!gone.live);
    assert_eq!(v3.read(b, &mut buf), Access::Unmapped);
    assert_eq!(v3.read(b + 64, &mut buf), Access::Unmapped);
    // history is intact: seeking backwards still sees the live block
    assert!(t.seek(2).allocation_at(b).unwrap().live);
}

#[test]
fn truncated_log_indexes_complete_steps() {
    let mut w = writer();
    let mut r = Rng(7);
    for n in 0..10 {
        w.step(&step(n, vec![random_line(&mut r, STACK)])).unwrap();
    }
    let full = w.into_inner();
    // cut inside the last step's line payload
    let cut = &full[..full.len() - 50];
    let t = Trace::index(cut).unwrap();
    assert_eq!(t.len(), 9);
    assert!(t.truncated());
    assert!(!t.max_steps_exceeded());
    assert_eq!(t.exit_code(), None);
    assert_eq!(t.step(8).line, 9);
    let mut b = [0u8; 4];
    let _ = t.seek(8).read(STACK, &mut b); // must not panic

    // a clean cut on a record boundary is not truncation
    let t2 = Trace::index(&full).unwrap();
    assert_eq!(t2.len(), 10);
    assert!(!t2.truncated());
}

#[test]
fn max_steps_flag_and_trailing_events() {
    let mut w = writer();
    w.stdout(1, b"a").unwrap();
    w.step(&step(0, vec![])).unwrap();
    w.stdout(1, b"bc").unwrap();
    w.stdout(2, b"err").unwrap();
    w.step(&step(1, vec![])).unwrap();
    w.error(2, 4, 0x10, "Invalid write of size 4").unwrap();
    w.end(-11).unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t.exit_code(), Some(-11));
    assert!(matches!(
        t.events(0),
        [Event::Stdout { fd: 1, bytes: b"a" }]
    ));
    assert_eq!(t.events(1).len(), 2);
    assert_eq!(t.stdout_at(0), b"a");
    assert_eq!(t.stdout_at(1), b"abc");
    // events after the final STEP attach to the virtual end step len()
    match t.trailing_events() {
        [Event::Error {
            kind: 2, message, ..
        }] => assert_eq!(*message, b"Invalid write of size 4"),
        other => panic!("{other:?}"),
    }
    assert_eq!(t.events(t.len()).len(), 1);
    let _ = t.seek(t.len());

    let mut w = writer();
    w.step(&step(0, vec![])).unwrap();
    w.max_steps().unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    assert!(t.max_steps_exceeded());
    assert_eq!(t.exit_code(), None);
    assert!(!t.truncated());
}

#[test]
fn seed_bytes_read_defined_until_overwritten() {
    let g = 0x60_0ff0u64; // straddles a page boundary
    let seed_bytes: Vec<u8> = (0..64u8).collect();
    let mut w = writer();
    w.step(&step(0, vec![])).unwrap();
    let mut data = [0xaa; 64];
    data[0] = 0xee;
    let mut vbits = [0xff; 64];
    vbits[1] = 0;
    w.step(&step(
        1,
        vec![DirtyLine {
            line_addr: 0x60_1000,
            data,
            vbits,
        }],
    ))
    .unwrap();
    let log = w.into_inner();
    let t = Trace::index_with_seed(
        &log,
        &[Segment {
            addr: g,
            bytes: &seed_bytes,
        }],
    )
    .unwrap();

    let mut out = [0u8; 64];
    let v0 = t.seek(0);
    assert_eq!(v0.read(g, &mut out), Access::Ok);
    assert_eq!(&out[..], &seed_bytes[..]);
    assert_eq!(v0.vbits(g, 64), Init::Defined);
    let mut one = [0u8; 1];
    assert_eq!(v0.read(g - 1, &mut one), Access::Unmapped);

    let v1 = t.seek(1);
    assert_eq!(v1.read(g, &mut out), Access::PartialUninit);
    assert_eq!(&out[..16], &seed_bytes[..16]); // below the overwritten line
    assert_eq!(out[16], 0xee);
    assert_eq!(out[17], 0xaa);
    assert_eq!(v1.vbits(g, 16), Init::Defined);
    assert_eq!(v1.vbits(g + 17, 1), Init::Undefined);
    // checkpoint 0 is the seed image
    assert_eq!(t.seek(0).read(g + 16, &mut one), Access::Ok);
    assert_eq!(one[0], 16);
    assert_eq!(CHECKPOINT_EVERY, 64);
}

#[test]
fn freed_bytes_stay_unmapped_under_shared_dirty_lines() {
    // A = [HEAP, HEAP+16) and B = [HEAP+16, HEAP+32) share one 64-byte line.
    let (a, b) = (HEAP, HEAP + 16);
    let line = |fill_b: u8| {
        let mut data = [0u8; 64];
        let mut vbits = [0u8; 64]; // A's bytes: zero data, zero validity
        data[16..32].fill(fill_b);
        vbits[16..32].fill(0xff);
        DirtyLine {
            line_addr: HEAP,
            data,
            vbits,
        }
    };
    let mut w = writer();
    w.alloc(a, 16, 0).unwrap();
    w.alloc(b, 16, 0).unwrap();
    w.step(&step(0, vec![])).unwrap();
    w.free(a, 0).unwrap();
    w.step(&step(1, vec![])).unwrap();
    w.step(&step(2, vec![line(7)])).unwrap(); // writing B dirties A's line later
    w.free(b, 0).unwrap();
    w.alloc(HEAP + 32, 16, 0).unwrap();
    w.step(&step(3, vec![line(9)])).unwrap(); // same step: free, then the line
    w.end(0).unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    let mut buf = [0u8; 16];
    for i in [2, 3] {
        let v = t.seek(i);
        assert_eq!(v.read(a, &mut buf), Access::Unmapped, "A at step {i}");
        assert_eq!(v.vbits(a, 16), Init::Undefined);
    }
    let v2 = t.seek(2);
    assert_eq!(v2.read(b, &mut buf), Access::Ok);
    assert_eq!(buf, [7; 16]);
    let v3 = t.seek(3);
    assert_eq!(
        v3.read(b, &mut buf),
        Access::Unmapped,
        "B freed in the same step"
    );
    assert_eq!(
        v3.read(HEAP + 32, &mut buf),
        Access::Uninit,
        "live block keeps its line bytes"
    );
}

#[test]
fn phase_two_recording_still_indexes() {
    use std::io::Read;
    let mut log = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("data/loops_returns.tlog.gz")[..])
        .read_to_end(&mut log)
        .unwrap();
    let reader = tracelog::LogReader::new(&log).unwrap();
    assert_eq!(reader.header().version, 1);
    assert!(reader.header().has_vbits());
    let trace = Trace::index(&log).unwrap();
    assert_eq!(trace.len(), 42);
    assert!(!trace.truncated());
}

#[test]
fn compact_lines_replay_across_checkpoints_and_preserve_mapping() {
    let mut w =
        LogWriter::new_with_flags(Vec::new(), Arch::Arm64, "x", tracelog::format::HDR_NO_VBITS)
            .unwrap();
    w.alloc(0x2000, 16, 0).unwrap();
    w.alloc(0x4000, 8, 0).unwrap();
    for i in 0..=CHECKPOINT_EVERY + 1 {
        if i == 1 {
            w.free(0x2000, 0).unwrap();
        }
        if i == CHECKPOINT_EVERY {
            w.alloc(0x2000, 16, 0).unwrap();
        }
        let lines = [0x2000, 0x2040]
            .into_iter()
            .map(|line_addr| DirtyLine {
                line_addr,
                data: [i as u8; 64],
                vbits: [0; 64],
            })
            .collect();
        w.step(&step(i as u64, lines)).unwrap();
    }
    w.end(0).unwrap();
    let log = w.into_inner();
    let trace = Trace::index(&log).unwrap();
    assert!(!trace.truncated());
    for i in [
        CHECKPOINT_EVERY + 1,
        0,
        CHECKPOINT_EVERY - 1,
        1,
        CHECKPOINT_EVERY,
    ] {
        assert_eq!(trace.dirty_lines(i), &[0x2000, 0x2040]);
        let view = trace.seek(i);
        let mut bytes = [0; 4];
        assert_eq!(view.read(0x2040, &mut bytes), Access::Ok);
        assert_eq!(bytes, [i as u8; 4]);
        assert_eq!(view.vbits(0x2040, 64), Init::Defined);
        assert_eq!(
            view.vbits(0x2000, 16),
            if (1..CHECKPOINT_EVERY).contains(&i) {
                Init::Undefined
            } else {
                Init::Defined
            }
        );
        assert_eq!(view.vbits(0x4000, 8), Init::Defined);
        assert_eq!(view.read(0x4000, &mut bytes), Access::Ok);
        view.read_vbits(0x4006, &mut bytes);
        assert_eq!(bytes, [255, 255, 0, 0]);
        assert_eq!(view.vbits(0x4006, 4), Init::Partial);
    }
}
