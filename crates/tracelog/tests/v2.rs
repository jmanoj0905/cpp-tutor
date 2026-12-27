use tracelog::{Arch, DirtyLine, LogError, LogReader, LogWriter, Record, StepRec};

#[test]
fn v1_logs_still_read() {
    // Independent v1 wire bytes. A load base of 1 must not be read as flags.
    let mut bytes = b"CPTL\x01\0\x02\x40\x01\0".to_vec();
    bytes.extend([1, 0, 0, 0, 8, 0, 0, 1]);
    bytes.extend(0x1000_u64.to_le_bytes());
    bytes.extend([0xaa; 64]);
    bytes.extend([0; 64]);
    bytes.extend([7, 0]);
    let reader = LogReader::new(&bytes).unwrap();
    assert_eq!(reader.header().load_base, 1);
    let mut records = reader.records();
    let step = records.next().unwrap();
    let (addr, data, vbits) = step.step_lines().unwrap().next().unwrap();
    assert_eq!(addr, 0x1000);
    assert_eq!(data, &[0xaa; 64]);
    assert_eq!(vbits, &[0; 64]);
    assert_eq!(records.next(), Some(Record::End { exit_code: 0 }));
}

#[test]
fn unknown_version_rejected_with_message() {
    let err = LogReader::new(b"CPTL\x63\0").err().unwrap();
    assert_eq!(err, LogError::UnsupportedVersion(99));
    assert!(err.to_string().contains("unsupported tracelog version 99"));
}

#[test]
fn v2_wire_omits_vbits_without_consuming_the_next_tag() {
    let mut bytes = b"CPTL\x02\0\x02\x40\x01\x04\x01x".to_vec();
    bytes.extend([1, 0, 0, 0, 8, 0, 0, 1]);
    bytes.extend(0x1000_u64.to_le_bytes());
    bytes.extend([0xcc; 64]);
    let r = LogReader::new(&bytes[..bytes.len() - 1]).unwrap();
    let mut incomplete = r.records();
    assert!(incomplete.next().is_none());
    assert!(incomplete.truncated());
    bytes.extend([7, 0]);
    let r = LogReader::new(&bytes).unwrap();
    assert_eq!(r.header().exe_path, "x");
    assert_eq!(r.header().load_base, 4);
    let mut records = r.records();
    let step = records.next().unwrap();
    let (addr, data, vbits) = step.step_lines().unwrap().next().unwrap();
    assert_eq!(addr, 0x1000);
    assert_eq!(data, &[0xcc; 64]);
    assert_eq!(vbits, &[0xff; 64]);
    assert_eq!(records.next(), Some(Record::End { exit_code: 0 }));
}

#[test]
fn v2_no_vbits_roundtrip() {
    use tracelog::format::HDR_NO_VBITS;
    let step = StepRec {
        ip: 1,
        sp: 2,
        fp: 3,
        line: 4,
        ret_reg: 0,
        saved: None,
        flags: 0,
        lines: vec![
            DirtyLine {
                line_addr: 64,
                data: [3; 64],
                vbits: [0; 64],
            },
            DirtyLine {
                line_addr: 128,
                data: [5; 64],
                vbits: [0xab; 64],
            },
        ],
    };
    for flags in [0, HDR_NO_VBITS] {
        let mut writer = LogWriter::new_with_flags(Vec::new(), Arch::Arm64, "x", flags).unwrap();
        writer.step(&step).unwrap();
        writer.end(1).unwrap();
        let bytes = writer.into_inner();
        let reader = LogReader::new(&bytes).unwrap();
        assert_eq!(reader.header().version, 3);
        assert_eq!(reader.header().has_vbits(), flags == 0);
        let mut records = reader.records();
        let record = records.next().unwrap();
        let Record::Step { lines, .. } = record else {
            panic!()
        };
        assert_eq!(lines.len(), 2 * if flags == 0 { 136 } else { 72 });
        let got = record.step_lines().unwrap().collect::<Vec<_>>();
        assert_eq!(got.len(), 2);
        for ((addr, data, vbits), want) in got.into_iter().zip(&step.lines) {
            assert_eq!(addr, want.line_addr);
            assert_eq!(data, &want.data);
            assert_eq!(vbits, if flags == 0 { &want.vbits } else { &[0xff; 64] });
        }
        assert_eq!(records.next(), Some(Record::End { exit_code: 1 }));
        assert!(!records.truncated());
    }
}

#[test]
fn reserved_or_missing_header_flags_are_rejected() {
    assert!(matches!(
        LogReader::new(b"CPTL\x02\0\x02\x40"),
        Err(LogError::TruncatedHeader)
    ));
    assert!(matches!(
        LogReader::new(b"CPTL\x02\0\x02\x40\x02\0\0"),
        Err(LogError::BadHeaderFlags(2))
    ));
    let mut out = Vec::new();
    assert!(LogWriter::new_with_flags(&mut out, Arch::Arm64, "x", 2).is_err());
    assert!(out.is_empty());
}

#[test]
fn v3_step_carries_the_saved_register_only_when_it_changed() {
    let step = |ip, saved| StepRec {
        ip,
        sp: 2,
        fp: 3,
        line: 4,
        ret_reg: 0,
        saved,
        flags: 1,
        lines: vec![],
    };
    let mut writer = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    writer.step(&step(1, Some(300))).unwrap();
    writer.step(&step(2, None)).unwrap();
    writer.end(0).unwrap();
    let bytes = writer.into_inner();
    assert_eq!(
        bytes,
        [
            b"CPTL\x03\0\x02\x40\0\0\x01x".as_slice(),
            &[1, 1, 2, 3, 8, 0, 5, 0xac, 2, 0], // flag 4: 300 follows the flags
            &[1, 2, 2, 3, 8, 0, 1, 0],
            &[7, 0],
        ]
        .concat()
    );
    let reader = LogReader::new(&bytes).unwrap();
    let got: Vec<_> = reader
        .records()
        .filter_map(|r| match r {
            Record::Step { saved, flags, .. } => Some((saved, flags)),
            _ => None,
        })
        .collect();
    assert_eq!(got, [(Some(300), 1), (None, 1)]);
}

#[test]
fn the_saved_register_flag_is_corrupt_before_version_3() {
    for header in [
        b"CPTL\x01\0\x02\x40\0\x01x".as_slice(),
        b"CPTL\x02\0\x02\x40\0\0\x01x",
    ] {
        let bytes = [header, &[1, 1, 2, 3, 8, 0, 4, 9, 0]].concat();
        let reader = LogReader::new(&bytes).unwrap();
        let mut records = reader.records();
        assert_eq!(records.next(), None);
        assert!(records.truncated());
    }
}
