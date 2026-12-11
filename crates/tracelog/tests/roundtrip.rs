use tracelog::*;

fn step_rec(n: u64) -> StepRec {
    StepRec {
        ip: 0x401000 + n,
        sp: 0x1ffe000 + n,
        fp: 0x1ffe100 + n,
        line: -(n as i32) - 3,
        ret_reg: 0xdead_beef_0000 + n,
        flags: 3,
        lines: vec![
            DirtyLine { line_addr: 0x1ffe000, data: [0xab; 64], vbits: [0xff; 64] },
            DirtyLine { line_addr: 0xffff_ffff_ffff_ffc0, data: [n as u8; 64], vbits: [0; 64] },
        ],
    }
}

fn sample() -> Vec<u8> {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, "/tmp/a.out").unwrap();
    w.step(&step_rec(1)).unwrap();
    w.alloc(0x5000, 40, 0).unwrap();
    w.free(0x5000, 0).unwrap();
    w.error(2, 4, 0x1234, "Invalid write of size 4").unwrap();
    w.stdout(1, b"hi\n\xff").unwrap();
    w.max_steps().unwrap();
    w.step(&step_rec(2)).unwrap();
    w.end(-11).unwrap();
    w.into_inner()
}

#[test]
fn writes_and_reads_every_record_kind() {
    let buf = sample();
    let r = LogReader::new(&buf).unwrap();
    assert_eq!(r.header().arch, Arch::Arm64);
    assert_eq!(r.header().line_size, 64);
    assert_eq!(r.header().exe_path, "/tmp/a.out");
    let mut it = r.records();
    let recs: Vec<_> = it.by_ref().collect();
    assert!(!it.truncated());
    assert_eq!(recs.len(), 8);
    match &recs[0] {
        Record::Step { ip, sp, fp, line, ret_reg, flags, n_lines, lines } => {
            let s = step_rec(1);
            assert_eq!(
                (*ip, *sp, *fp, *line, *ret_reg, *flags),
                (s.ip, s.sp, s.fp, s.line, s.ret_reg, s.flags)
            );
            assert_eq!(*n_lines, 2);
            let got: Vec<_> = LineIter::new(lines, *n_lines)
                .map(|(a, d, v)| (a, d.to_vec(), v.to_vec()))
                .collect();
            assert_eq!(got.len(), 2);
            assert_eq!(got[0].0, 0x1ffe000);
            assert_eq!(got[1].0, 0xffff_ffff_ffff_ffc0);
            assert_eq!(got[0].1, vec![0xab; 64]);
            assert_eq!(got[1].2, vec![0; 64]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(recs[1], Record::Alloc { addr: 0x5000, size: 40, kind: 0 });
    assert_eq!(recs[2], Record::Free { addr: 0x5000, kind: 0 });
    assert_eq!(
        recs[3],
        Record::Error { kind: 2, size: 4, addr: 0x1234, message: "Invalid write of size 4" }
    );
    assert_eq!(recs[4], Record::Stdout { fd: 1, bytes: b"hi\n\xff" });
    assert_eq!(recs[5], Record::MaxSteps);
    assert_eq!(recs[7], Record::End { exit_code: -11 });
    let again: Vec<_> = r.records().collect();
    assert_eq!(recs, again);
}

#[test]
fn truncated_tail_yields_complete_records() {
    let full = sample();
    let all: Vec<_> = LogReader::new(&full).unwrap().records().collect();
    // Drop END (1 tag + 1 varint byte) and 20 bytes from the second STEP.
    let cut = &full[..full.len() - 2 - 20];
    let r = LogReader::new(cut).unwrap();
    let mut it = r.records();
    let recs: Vec<_> = it.by_ref().collect();
    assert!(it.truncated());
    assert_eq!(recs.len(), 6);
    assert_eq!(&recs[..], &all[..6]);
}

#[test]
fn rejects_bad_magic() {
    let mut buf = sample();
    buf[0] = b'X';
    assert!(matches!(LogReader::new(&buf), Err(LogError::BadMagic)));
}
