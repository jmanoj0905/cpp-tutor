use tracelog::{Arch, DirtyLine, LogReader, LogWriter, Parsed, PrefixCursor, StepRec};

#[test]
fn cut_every_byte_resumes_exactly_once() {
    for (version, flags) in [(1, 0), (2, 0), (2, 1)] {
        let mut log = Vec::new();
        let mut w =
            LogWriter::new_with_base_and_flags(&mut log, Arch::Arm64, u64::MAX, "/é", flags)
                .unwrap();
        w.alloc(0x1000, 256, 2).unwrap();
        let mut step = StepRec {
            ip: u64::MAX,
            sp: 128,
            fp: 300,
            line: i32::MIN,
            ret_reg: 0,
            saved: None,
            flags: 3,
            lines: vec![],
        };
        w.step(&step).unwrap();
        step.lines = vec![
            DirtyLine {
                line_addr: 0x1000,
                data: [7; 64],
                vbits: [0xff; 64]
            };
            3000
        ];
        w.step(&step).unwrap();
        w.free(0x1000, 2).unwrap();
        w.error(2, 256, 0x1000, "bad").unwrap();
        w.stdout(1, &[0xff; 300]).unwrap();
        if version == 1 {
            w.max_steps().unwrap();
            log[4] = 1;
            log.remove(8);
        } else {
            w.end(-129).unwrap();
        }

        let reader = LogReader::new(&log).unwrap();
        let mut expected = std::iter::once(Parsed::Header(reader.header().clone()))
            .chain(reader.records().map(Parsed::Record));
        let mut cursor = PrefixCursor::new();
        let mut start = 0;
        for end in 0..=log.len() {
            match cursor.push(&log[start..end]).unwrap() {
                Parsed::NeedMore { minimum } => {
                    assert!(minimum > end - start && minimum <= log.len() - start);
                    assert_eq!(cursor.offset(), start as u64);
                }
                item => {
                    assert_eq!(Some(item), expected.next());
                    assert_eq!(cursor.offset(), end as u64);
                    start = end;
                }
            }
        }
        assert_eq!(start, log.len());
        assert!(expected.next().is_none());
        assert_eq!(cursor.push(&[]).unwrap(), Parsed::NeedMore { minimum: 1 });
    }
}

#[test]
fn bad_varint_is_not_need_more() {
    let mut c = PrefixCursor::new();
    let header = b"CPTL\x01\0\x02\x40";
    let mut bytes = header.to_vec();
    bytes.extend([0x80; 9]);
    assert!(matches!(c.push(&bytes), Ok(Parsed::NeedMore { .. })));
    bytes.push(2);
    assert!(c.push(&bytes).is_err());
    assert_eq!(c.offset(), 0);
    c.push(b"CPTL\x01\0\x02\x40\0\0").unwrap();
    for bad in [
        &[8][..],
        &[1, 0, 0, 0, 0, 0, 4],
        &[5, 0x80, 2],
        &[7, 255, 255, 255, 255, 255, 255, 255, 255, 255, 2],
        &[5, 1, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1],
    ] {
        assert!(c.push(bad).is_err(), "{bad:?}");
        assert_eq!(c.offset(), 10);
    }
}
