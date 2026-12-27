use engine::{Access, Event, LogRange, Segment, Trace, TraceBuilder};
use std::sync::Arc;
use tracelog::{Arch, DirtyLine, LogReader, LogWriter, StepRec};

fn step(i: u64) -> StepRec {
    StepRec {
        ip: 0x1000 + i,
        sp: 32768 - i,
        fp: 32784 - i,
        line: i as i32,
        ret_reg: i * 3,
        saved: None,
        flags: (i % 4) as u8,
        lines: vec![DirtyLine {
            line_addr: 0x2000,
            data: [i as u8; 64],
            vbits: [0xf0; 64],
        }],
    }
}

fn compare(t: &Trace, other: &Trace) {
    assert_eq!(
        (t.arch(), t.load_base(), t.exe_path(), t.len()),
        (
            other.arch(),
            other.load_base(),
            other.exe_path(),
            other.len()
        )
    );
    assert_eq!(
        (t.exit_code(), t.max_steps_exceeded(), t.truncated()),
        (
            other.exit_code(),
            other.max_steps_exceeded(),
            other.truncated()
        )
    );
    for i in 0..=t.len() {
        if i < t.len() {
            assert_eq!(t.step(i), other.step(i));
            assert_eq!(t.dirty_lines(i), other.dirty_lines(i));
        }
        assert_eq!(t.events(i), other.events(i));
        assert_eq!(t.stdout_at(i), other.stdout_at(i));
        let (a, b) = (t.seek(i), other.seek(i));
        for addr in [0x2000, 0x3000, 0x5000] {
            assert_eq!(a.allocation_at(addr), b.allocation_at(addr));
            let (mut x, mut y) = ([0; 64], [0; 64]);
            assert_eq!(a.read(addr, &mut x), b.read(addr, &mut y));
            assert_eq!(x, y);
            a.read_vbits(addr, &mut x);
            b.read_vbits(addr, &mut y);
            assert_eq!(x, y);
        }
    }
}

#[test]
fn one_byte_feeds_equal_seeded_batch() {
    for flags in [0, 1] {
        let mut w =
            LogWriter::new_with_base_and_flags(Vec::new(), Arch::Amd64, 0x4000, "/é", flags)
                .unwrap();
        w.alloc(0x3000, 12, 0).unwrap();
        for i in 0..130 {
            if i == 64 {
                w.free(0x3000, 0).unwrap();
            }
            if i % 9 == 0 {
                w.stdout(1, &[i as u8, 255]).unwrap();
            }
            w.step(&step(i)).unwrap();
        }
        w.stdout(2, b"err").unwrap();
        w.error(3, 1, 2, "invalid").unwrap();
        w.end(-1).unwrap();
        let log = w.into_inner();
        let seed = [Segment {
            addr: 0x5000,
            bytes: &[77; 64],
        }];
        let mut b = TraceBuilder::new(LogReader::new(&log).unwrap().header(), &seed);
        let mut steps = 0;
        let mut committed = 0;
        for (offset, x) in log.iter().enumerate() {
            let stats = b
                .feed(LogRange::new(offset as u64, Arc::from([*x])))
                .unwrap();
            steps += stats.steps;
            committed += stats.bytes;
            assert_eq!(stats.terminal, offset + 1 == log.len());
        }
        assert_eq!((steps, committed), (130, log.len() as u64));
        let t = b.finish().unwrap();
        compare(&t, &Trace::index_with_seed(&log, &seed).unwrap());
        for i in 0..t.len() {
            let mut bytes = [0; 64];
            let view = t.seek(i);
            view.read(0x2000, &mut bytes);
            assert_eq!(bytes, [i as u8; 64]);
            view.read_vbits(0x2000, &mut bytes);
            assert_eq!(bytes, [if flags == 0 { 0xf0 } else { 255 }; 64]);
            assert_eq!(view.allocation_at(0x3000).unwrap().live, i < 64);
            assert_eq!(view.read(0x5000, &mut bytes), Access::Ok);
            assert_eq!(bytes, [77; 64]);
        }
    }
}

#[test]
fn old_snapshot_does_not_gain_trailing_events() {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    w.alloc(0x3000, 16, 0).unwrap();
    w.stdout(1, b"a").unwrap();
    w.step(&step(0)).unwrap();
    w.stdout(1, b"b").unwrap();
    w.free(0x3000, 0).unwrap();
    w.step(&step(1)).unwrap();
    w.max_steps().unwrap();
    let log = w.into_inner();
    let cut = log.len() - 2;
    let mut b = TraceBuilder::new(LogReader::new(&log).unwrap().header(), &[]);
    let empty = b.snapshot();
    b.feed(LogRange::new(0, Arc::from(&log[..cut]))).unwrap();
    let old = b.snapshot();
    assert!(!old.truncated());
    assert!(b
        .feed(LogRange::new(cut as u64 + 1, Arc::from(&log[cut..])))
        .is_err());
    b.feed(LogRange::new(cut as u64, Arc::from(&log[cut..])))
        .unwrap();
    compare(&b.finish().unwrap(), &Trace::index(&log).unwrap());
    assert!(empty.is_empty() && empty.events(0).is_empty());
    assert_eq!(old.len(), 1);
    assert!(old.seek(0).allocation_at(0x3000).unwrap().live);
    assert!(!old.seek(1).allocation_at(0x3000).unwrap().live);
    assert_eq!(old.stdout_at(1), b"ab");
    assert!(!old.max_steps_exceeded());
    for end in [cut, log.len() - 1] {
        let mut b = TraceBuilder::new(LogReader::new(&log).unwrap().header(), &[]);
        b.feed(LogRange::new(0, Arc::from(&log[..end]))).unwrap();
        compare(&b.finish().unwrap(), &Trace::index(&log[..end]).unwrap());
    }
}

#[test]
fn sealed_ranges_survive_unlink_and_share_bytes_across_blocks() {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    w.stdout(1, b"shared").unwrap();
    for i in 0..4096 {
        w.step(&step(i)).unwrap();
    }
    w.alloc(0x3000, 8, 0).unwrap();
    let log = w.into_inner();
    let mut b = TraceBuilder::new(LogReader::new(&log).unwrap().header(), &[]);
    let path = std::env::temp_dir().join(format!("e1-{}.tlog", std::process::id()));
    let mut file = std::fs::File::create_new(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    use std::io::{Read, Seek, Write};
    file.write_all(&log).unwrap();
    file.rewind().unwrap();
    let mut data = Vec::new();
    file.read_to_end(&mut data).unwrap();
    drop(file);
    let bytes: Arc<[u8]> = data.into();
    let ptr = bytes.as_ptr_range();
    b.feed(LogRange::new(0, bytes)).unwrap();
    let old = b.snapshot();
    b.feed(LogRange::new(
        log.len() as u64,
        Arc::from([3, 128, 96, 0, 1, 0, 0, 0, 0, 0, 0, 0, 7, 0]),
    ))
    .unwrap();
    let t = b.finish().unwrap();
    for trace in [&old, &t] {
        let [Event::Stdout { bytes, .. }] = trace.events(0) else {
            panic!()
        };
        assert!(ptr.contains(&bytes.as_ptr()));
        assert_eq!(bytes.as_ref(), b"shared");
        let mut out = [0];
        trace.seek(4095).read(0x2000, &mut out);
        assert_eq!(out, [255]);
    }
    assert_eq!(old.trailing_events().len(), 1);
    assert_eq!(t.allocations_between(4094, 4096).count(), 2);
    assert!(!t.seek(4096).allocation_at(0x3000).unwrap().live);
    compare(&old, &Trace::index(&log).unwrap());
}

#[test]
fn corrupt_body_preserves_empty_trace_with_virtual_events() {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    w.alloc(0x3000, 16, 0).unwrap();
    let mut log = w.into_inner();
    let offset = log.len() as u64;
    log.extend([8, 7, 0]);
    let mut b = TraceBuilder::new(LogReader::new(&log).unwrap().header(), &[]);
    assert_eq!(
        b.feed(LogRange::new(0, Arc::from(log.as_slice())))
            .unwrap_err(),
        engine::IndexError::Corrupt(offset)
    );
    let t = b.finish().unwrap();
    compare(&t, &Trace::index(&log).unwrap());
    assert_eq!(t.allocations_between(0, 0).count(), 0);
    assert!(t.seek(0).allocation_at(0x3000).unwrap().live);
}
