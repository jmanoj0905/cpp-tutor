use tracelog::*;

fn step_rec(n: u64) -> StepRec {
    StepRec {
        ip: 0x401000 + n,
        sp: 0x1ffe000 + n,
        fp: 0x1ffe100 + n,
        line: -(n as i32) - 3,
        ret_reg: 0xdead_beef_0000 + n,
        saved: None,
        flags: 3,
        lines: vec![
            DirtyLine {
                line_addr: 0x1ffe000,
                data: [0xab; 64],
                vbits: [0xff; 64],
            },
            DirtyLine {
                line_addr: 0xffff_ffff_ffff_ffc0,
                data: [n as u8; 64],
                vbits: [0; 64],
            },
        ],
    }
}

fn sample() -> Vec<u8> {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0x400_0000, "/tmp/a.out").unwrap();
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
    assert_eq!(r.header().load_base, 0x400_0000);
    assert_eq!(r.header().exe_path, "/tmp/a.out");
    let mut it = r.records();
    let recs: Vec<_> = it.by_ref().collect();
    assert!(!it.truncated());
    assert_eq!(recs.len(), 8);
    match &recs[0] {
        Record::Step {
            ip,
            sp,
            fp,
            line,
            ret_reg,
            saved: _,
            flags,
            n_lines,
            lines,
        } => {
            let s = step_rec(1);
            assert_eq!(
                (*ip, *sp, *fp, *line, *ret_reg, *flags),
                (s.ip, s.sp, s.fp, s.line, s.ret_reg, s.flags)
            );
            assert_eq!(*n_lines, 2);
            let _ = lines;
            let got: Vec<_> = recs[0]
                .step_lines()
                .unwrap()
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
    assert_eq!(
        recs[1],
        Record::Alloc {
            addr: 0x5000,
            size: 40,
            kind: 0
        }
    );
    assert_eq!(
        recs[2],
        Record::Free {
            addr: 0x5000,
            kind: 0
        }
    );
    assert_eq!(
        recs[3],
        Record::Error {
            kind: 2,
            size: 4,
            addr: 0x1234,
            message: b"Invalid write of size 4"
        }
    );
    assert_eq!(
        recs[4],
        Record::Stdout {
            fd: 1,
            bytes: b"hi\n\xff"
        }
    );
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

fn full_log() -> Vec<u8> {
    let mut w = LogWriter::new(Vec::new(), Arch::Amd64, 0x10_8000, "/x").unwrap();
    w.step(&step_rec(1)).unwrap();
    w.alloc(1 << 63, u64::MAX, 3).unwrap();
    w.free(0x10, 2).unwrap();
    w.error(6, 1, 2, "bad \u{e9}").unwrap();
    w.stdout(2, b"x").unwrap();
    w.max_steps().unwrap();
    w.end(7).unwrap();
    w.into_inner()
}

#[test]
fn every_prefix_is_a_prefix_of_the_full_read() {
    let buf = full_log();
    let full: Vec<_> = LogReader::new(&buf).unwrap().records().collect();
    assert_eq!(full.len(), 7);
    let mut header_ok = 0;
    for n in 0..=buf.len() {
        match LogReader::new(&buf[..n]) {
            Err(e) => {
                assert_eq!(header_ok, 0, "header error after header parsed");
                assert!(
                    matches!(e, LogError::TruncatedHeader | LogError::BadMagic) || n < 4,
                    "{e:?}"
                );
                if n >= 4 {
                    assert_eq!(e, LogError::TruncatedHeader);
                }
            }
            Ok(r) => {
                header_ok += 1;
                let mut it = r.records();
                let got: Vec<_> = it.by_ref().collect();
                assert_eq!(&got[..], &full[..got.len()]);
                if n == buf.len() {
                    assert!(!it.truncated());
                    assert_eq!(got.len(), full.len());
                }
            }
        }
    }
    // an empty prefix has no magic at all
    assert!(LogReader::new(&buf[..0]).is_err());
}

#[test]
fn truncated_flag_matches_record_boundaries() {
    let buf = full_log();
    let hdr = 4 + 2 + 1 + 1 + 1 + 3 + 1 + 2; // magic, ver, arch, line, flags, load base 0x108000, len, "/x"
    let mut boundaries = vec![hdr];
    // record sizes found by reading prefixes: a boundary is where truncated()==false
    for n in hdr..=buf.len() {
        let r = LogReader::new(&buf[..n]).unwrap();
        let mut it = r.records();
        let _: Vec<_> = it.by_ref().collect();
        if !it.truncated() && n != hdr {
            boundaries.push(n);
        }
    }
    assert_eq!(boundaries.len(), 8); // header + 7 records
    assert_eq!(*boundaries.last().unwrap(), buf.len());
}

#[test]
fn unknown_tag_truncates() {
    let mut buf = full_log();
    buf.push(0x63);
    buf.push(0);
    let r = LogReader::new(&buf).unwrap();
    let mut it = r.records();
    assert_eq!(it.by_ref().count(), 7);
    assert!(it.truncated());
}

#[test]
fn zero_line_step_and_extreme_values() {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, u64::MAX, "").unwrap();
    let s = StepRec {
        ip: u64::MAX,
        sp: u64::MAX,
        fp: 0,
        line: i32::MIN,
        ret_reg: u64::MAX,
        saved: None,
        flags: 0,
        lines: vec![],
    };
    w.step(&s).unwrap();
    w.end(i32::MIN).unwrap();
    w.alloc(u64::MAX, u64::MAX, 0).unwrap();
    let buf = w.into_inner();
    let r = LogReader::new(&buf).unwrap();
    assert_eq!(r.header().load_base, u64::MAX);
    let mut it = r.records();
    let recs: Vec<_> = it.by_ref().collect();
    assert!(!it.truncated());
    assert_eq!(
        recs[0],
        Record::Step {
            ip: u64::MAX,
            sp: u64::MAX,
            fp: 0,
            line: i32::MIN,
            ret_reg: u64::MAX,
            saved: None,
            flags: 0,
            n_lines: 0,
            lines: &[]
        }
    );
    assert_eq!(recs[0].step_lines().unwrap().count(), 0);
    assert_eq!(
        recs[1],
        Record::End {
            exit_code: i32::MIN
        }
    );
    assert_eq!(
        recs[2],
        Record::Alloc {
            addr: u64::MAX,
            size: u64::MAX,
            kind: 0
        }
    );
}

fn body(bytes: &[u8]) -> Vec<u8> {
    let mut b = b"CPTL\x01\x00\x02\x40\x00\x00".to_vec(); // load base 0, empty path
    b.extend_from_slice(bytes);
    b
}

fn read_all(buf: &[u8]) -> (usize, bool) {
    let r = LogReader::new(buf).unwrap();
    let mut it = r.records();
    let n = it.by_ref().count();
    (n, it.truncated())
}

#[test]
fn non_utf8_error_message_is_kept() {
    let buf = body(&[4, 1, 4, 0, 2, 0xff, 0xfe]);
    let r = LogReader::new(&buf).unwrap();
    let recs: Vec<_> = r.records().collect();
    assert_eq!(
        recs,
        vec![Record::Error {
            kind: 1,
            size: 4,
            addr: 0,
            message: &[0xff, 0xfe]
        }]
    );
}

#[test]
fn corruption_is_truncation_not_masking() {
    assert_eq!(read_all(&body(&[2, 1, 1, 0x80, 0x02])), (0, true)); // alloc kind 256
    assert_eq!(read_all(&body(&[5, 0x80, 0x02, 0])), (0, true)); // fd 256
    assert_eq!(read_all(&body(&[1, 0, 0, 0, 0, 0, 4, 0])), (0, true)); // flags 4 reserved
    assert_eq!(
        read_all(&body(&[1, 0, 0, 0, 0xfe, 0xff, 0xff, 0xff, 0x1f, 0, 0, 0])),
        (0, true)
    ); // line > i32
    assert_eq!(
        read_all(&body(&[7, 0xfe, 0xff, 0xff, 0xff, 0x1f])),
        (0, true)
    ); // exit code > i32
       // 10-byte varint overflowing u64, and an 11-byte one
    let mut ov = vec![3];
    ov.extend([0xff; 9]);
    ov.push(0x02);
    ov.extend([0, 0]);
    assert_eq!(read_all(&body(&ov)), (0, true));
    let mut long = vec![3];
    long.extend([0x80; 10]);
    long.extend([0, 0]);
    assert_eq!(read_all(&body(&long)), (0, true));
    // u64::MAX (10 bytes, last 0x01) is fine
    let mut ok = vec![3];
    ok.extend([0xff; 9]);
    ok.push(0x01);
    ok.push(0);
    assert_eq!(read_all(&body(&ok)), (1, false));
}
