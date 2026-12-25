use super::stream::{EndFacts, RawPoint, StepBuilder};
use super::*;
use runner::Limits;
use tracelog::{Arch, LogWriter, StepRec};

fn same(a: &StepRow, b: &StepRow) {
    assert_eq!(
        (
            a.raw,
            a.line,
            a.event,
            a.ret_value,
            a.stdout_len,
            &a.error,
            &a.frame_source
        ),
        (
            b.raw,
            b.line,
            b.event,
            b.ret_value,
            b.stdout_len,
            &b.error,
            &b.frame_source
        )
    );
    assert!(a.frames.iter().eq(b.frames.iter()));
}

fn check(points: &[(i32, usize, u64)], end: u8, cap: u32, legacy: bool) {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    let mut keys = Vec::new();
    for (i, &(line, n, base)) in points.iter().enumerate() {
        w.step(&StepRec {
            ip: i as u64,
            fp: base,
            sp: 1,
            line,
            ret_reg: i as u64,
            flags: 0,
            lines: vec![],
        })
        .unwrap();
        keys.push(
            (0..n)
                .map(|d| FrameKey {
                    func: None,
                    name: if base == 2 {
                        "???"
                    } else if d == 0 {
                        "main"
                    } else {
                        "foo"
                    },
                    line: if d + 1 == n { line } else { 2 },
                    frame_id: FrameId {
                        depth: d as u16,
                        fp: base + d as u64,
                    },
                })
                .collect::<SmallVec<[_; 16]>>(),
        );
    }
    match end {
        0 => w.end(0).unwrap(),
        1 => w.max_steps().unwrap(),
        2 => w.end(139).unwrap(),
        3 => w.error(1, 4, 42, "bad").unwrap(),
        _ => {}
    }
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    let source = "return 42;\nfoo();\nbar();";
    let error = (end == 2).then_some("crash");
    let expected = build_from_keys(
        &t,
        |i| keys[i].clone(),
        |r| fingerprint(r, 0),
        source,
        error,
        cap as usize,
    );
    let mut builder = StepBuilder::new(
        source,
        if legacy {
            Limits::legacy()
        } else {
            Limits {
                display_cap: cap,
                ..Limits::raised()
            }
        },
    );
    for (i, fs) in keys.iter().enumerate() {
        builder.push(RawPoint::new(&t, i, fs));
        if i == 1 && points[0] == (1, 1, 1) && points[1] == (1, 1, 1) {
            assert_eq!(builder.rows.len(), 1);
        }
        if !matches!(expected.label, Some(Label::InfiniteLoop { .. })) {
            for (j, r) in builder.rows.iter().enumerate() {
                same(&r.borrowed(), &expected.rows[j]);
            }
        }
    }
    let (rows, label) = builder.finish_with(
        EndFacts::new(&t, error, false),
        |r| fingerprint(&r.borrowed(), 0),
        |_, _| false,
    );
    assert_eq!(rows.len(), expected.rows.len());
    for (r, want) in rows.iter().zip(&expected.rows) {
        same(&r.borrowed(), want);
    }
    assert_eq!(label, expected.label);
}

#[test]
fn every_stable_prefix_and_terminal_result_matches_the_vector_passes() {
    let mut seed = 712345u64;
    for case in 0..50 {
        let mut points = vec![(1, 1, 1); 2];
        for _ in 0..100 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            points.push((
                ((seed >> 32) % 4) as i32,
                ((seed >> 36) % 5) as usize,
                match (seed >> 40) % 12 {
                    0 => 0,
                    1 => 2,
                    2 => 3,
                    _ => 1,
                },
            ));
        }
        check(&points, case % 5, 2000, true);
    }
    let mut one_liner = vec![(2, 1, 1)];
    one_liner.extend(std::iter::repeat_n((1, 2, 1), 1000));
    one_liner.extend([(2, 1, 1), (3, 1, 1)]);
    check(&one_liner, 0, 2000, true);
    check(&vec![(1, 1, 1); 2000], 1, 2000, true);
    for cap in [2, 3, 4] {
        check(&[(1, 1, 1), (2, 1, 1), (3, 1, 1)], 0, cap, false);
    }
    check(
        &[(1, 1, 1), (2, 1, 1), (1, 1, 1), (3, 1, 1), (1, 1, 1)],
        4,
        2000,
        true,
    );
}

#[test]
fn distinct_visible_int_rejects_a_candidate_but_equal_int_still_needs_full_decode() {
    use std::io::Read;
    let data = |name: &str| {
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(
            std::fs::File::open(format!("tests/data/loops_returns.{name}.gz")).unwrap(),
        )
        .read_to_end(&mut bytes)
        .unwrap();
        bytes
    };
    let log = data("tlog");
    let p = crate::program::Program::load(&data("exe"), &log).unwrap();
    let t = p.trace(&log).unwrap();
    let sites = CallSites::build(&t, &p.syms);
    let inp = Inputs {
        trace: &t,
        model: &p.model,
        syms: &p.syms,
        sites: &sites,
    };
    let mut rows = Vec::new();
    for raw in 0..t.len() {
        if t.step(raw).line == 6 {
            let keys = frame_keys_at(&t, &p.model, &p.syms, &sites, raw, &t.seek(raw));
            let mut b = StepBuilder::new("", Limits::legacy());
            b.push(RawPoint::new(&t, raw, &keys));
            let (r, _) = b.finish_with(EndFacts::new(&t, None, false), |_| 0, |_, _| false);
            rows.push(r[0].clone());
        }
    }
    let last = rows.last().unwrap();
    let mut reject = stream::visible_difference(inp);
    assert!(rows.iter().any(|r| reject(r, last)));
    assert!(!reject(last, last));
}
