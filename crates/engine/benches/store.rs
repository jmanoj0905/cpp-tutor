use criterion::{criterion_group, criterion_main, Criterion};
use engine::Trace;
use std::hint::black_box;
use tracelog::{Arch, DirtyLine, LogWriter, StepRec};

/// 2,000 steps x 20 dirty lines: 16 on a 64 KiB stack, 4 in a 256 KiB heap,
/// with a malloc every 50 steps.
fn synthetic_log() -> Vec<u8> {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "/bench/a.out").unwrap();
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    let mut rnd = || {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    };
    for n in 0..2000u64 {
        if n % 50 == 0 {
            w.alloc(0x5000_0000 + n * 64, 48, 1).unwrap();
        }
        let lines = (0..20)
            .map(|k| {
                let r = rnd();
                let addr = if k < 16 {
                    0x7fff_0000 + (r % 1024) * 64
                } else {
                    0x5000_0000 + (r % 4096) * 64
                };
                DirtyLine {
                    line_addr: addr,
                    data: [r as u8; 64],
                    vbits: [0xff; 64],
                }
            })
            .collect();
        w.step(&StepRec {
            ip: 0x40_0000 + n * 4,
            sp: 0x7fff_8000,
            fp: 0x7fff_8100,
            line: (n % 40) as i32 + 1,
            ret_reg: n,
            flags: 0,
            lines,
        })
        .unwrap();
    }
    w.end(0).unwrap();
    w.into_inner()
}

fn bench(c: &mut Criterion) {
    let log = synthetic_log();
    c.bench_function("index_2000_steps", |b| {
        b.iter(|| Trace::index(black_box(&log)).unwrap())
    });
    let t = Trace::index(&log).unwrap();
    c.bench_function("seek_worst_case", |b| {
        b.iter(|| t.seek(black_box(1983)).allocation_at(0))
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
