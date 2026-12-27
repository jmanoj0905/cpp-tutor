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
            saved: None,
            flags: 0,
            lines,
        })
        .unwrap();
    }
    w.end(0).unwrap();
    w.into_inner()
}

/// 10,000 live 32-byte heap blocks allocated in step 0, then 200 steps
/// each freeing one block and allocating another: every replay window
/// starts with an ALLOC/FREE, so `seek` pays for the allocation map's
/// copy-on-write (a known risk for programs with many blocks).
fn many_blocks_log() -> Vec<u8> {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "/bench/a.out").unwrap();
    for k in 0..10_000u64 {
        w.alloc(0x5000_0000 + k * 48, 32, 1).unwrap();
    }
    for n in 0..200u64 {
        if n > 0 {
            w.free(0x5000_0000 + n * 48, 1).unwrap();
            w.alloc(0x6000_0000 + n * 48, 32, 1).unwrap();
        }
        let lines = vec![DirtyLine {
            line_addr: 0x7fff_0000 + (n % 64) * 64,
            data: [n as u8; 64],
            vbits: [0xff; 64],
        }];
        w.step(&StepRec {
            ip: 0x40_0000 + n * 4,
            sp: 0x7fff_8000,
            fp: 0x7fff_8100,
            line: (n % 40) as i32 + 1,
            ret_reg: n,
            saved: None,
            flags: 0,
            lines,
        })
        .unwrap();
    }
    w.end(0).unwrap();
    w.into_inner()
}

/// Generate bounded batches without holding a second copy of the log.
/// Each batch is a fresh immutable range. Publish every 16k STEPs and
/// retain the previous snapshot until the replacement is ready.
fn scale(n: usize, flags: u8) {
    use engine::frames::{frame_keys_at, CallSites};
    use engine::program::Program;
    use engine::{LogRange, TraceBuilder};
    use std::io::Read;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tracelog::LogReader;

    let mut exe = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("../tests/data/loops_returns.exe.gz")[..])
        .read_to_end(&mut exe)
        .unwrap();
    let mut sample = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("../tests/data/loops_returns.tlog.gz")[..])
        .read_to_end(&mut sample)
        .unwrap();
    let program = Program::load(&exe, &sample).unwrap();
    let ip = Trace::index(&sample).unwrap().step(0).ip;
    let mut w =
        LogWriter::new_with_base_and_flags(Vec::new(), Arch::Arm64, program.bias, "x", flags)
            .unwrap();
    w.step(&StepRec {
        ip,
        sp: 1,
        fp: 1,
        line: 1,
        ret_reg: 0,
        saved: None,
        flags: 1,
        lines: vec![DirtyLine {
            line_addr: 4096,
            data: [7; 64],
            vbits: [255; 64],
        }],
    })
    .unwrap();
    let bytes = w.into_inner();
    let mut cursor = tracelog::PrefixCursor::new();
    cursor.push(&bytes).unwrap();
    let (header, step) = bytes.split_at(cursor.offset() as usize);
    let mut builder = TraceBuilder::new(
        LogReader::new(&bytes).unwrap().header(),
        &program.seed.segments(),
    );
    let mut latest = builder.snapshot();
    let mut replay = latest.forward();
    let mut sites = CallSites::default();
    let (mut active, mut feed) = (Duration::ZERO, Duration::ZERO);
    let mut offset = 0;
    let mut chunk = Vec::from(header);
    for i in 1..=n {
        chunk.extend_from_slice(step);
        if i == n {
            chunk.extend([7, 0]);
        }
        if chunk.len() < 65536 && i < n {
            continue;
        }
        let start = Instant::now();
        let len = chunk.len();
        let range = LogRange::new(offset, Arc::from(&chunk[..]));
        builder.feed(range).unwrap();
        feed += start.elapsed();
        offset += len as u64;
        chunk.clear();
        if i - latest.len() >= 16384 || i == n {
            let from = latest.len();
            latest = builder.snapshot();
            for raw in from..latest.len() {
                sites.push(&latest.step(raw), None, &program.syms);
                let mem = replay.advance(&latest).unwrap();
                black_box(frame_keys_at(
                    &latest,
                    &program.model,
                    &program.syms,
                    &sites,
                    raw,
                    mem,
                ));
            }
        }
        active += start.elapsed();
    }
    let trace = builder.finish().unwrap();
    assert_eq!(trace.len(), n);
    assert_eq!(trace.exit_code(), Some(0));
    let stats = trace.store_stats();
    let raw = stats.column_bytes + sites.storage_bytes();
    let mut probes = Vec::new();
    for raw in (stats.checkpoint_spacing - 1..n).step_by(stats.checkpoint_spacing) {
        black_box(trace.seek(raw));
        let start = Instant::now();
        black_box(trace.seek(raw));
        probes.push(start.elapsed());
    }
    probes.sort_unstable();
    let p99 = probes[probes.len() * 99 / 100];
    let worst = probes.last().unwrap();
    eprintln!(
        "{n} steps, feed {:.0}/s, with snapshots/sites/forward keys {:.0}/s, \
         raw+sites {raw} ({:.2} B/step), warm window-end seek p99 {p99:?}, \
         worst {worst:?} ({} probes), {stats:?}",
        n as f64 / feed.as_secs_f64(),
        n as f64 / active.as_secs_f64(),
        raw as f64 / n as f64,
        probes.len(),
    );
    assert!(raw <= 165 << 20 && stats.checkpoint_bytes <= 128 << 20);
    black_box(latest);
}

fn bench(c: &mut Criterion) {
    scale(1_000_000, 0);
    scale(3_000_000, tracelog::format::HDR_NO_VBITS);
    let log = synthetic_log();
    c.bench_function("index_2000_steps", |b| {
        b.iter(|| Trace::index(black_box(&log)).unwrap())
    });
    let t = Trace::index(&log).unwrap();
    c.bench_function("seek_worst_case", |b| {
        b.iter(|| t.seek(black_box(1983)).allocation_at(0))
    });
    let log = many_blocks_log();
    let t = Trace::index(&log).unwrap();
    c.bench_function("seek_10k_heap_blocks", |b| {
        b.iter(|| t.seek(black_box(127)).allocation_at(0x5000_0000))
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
