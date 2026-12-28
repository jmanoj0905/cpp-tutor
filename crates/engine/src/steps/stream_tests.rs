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
    check_with(points, end, cap, legacy, |_| 0);
}

fn check_with(
    points: &[(i32, usize, u64)],
    end: u8,
    cap: u32,
    legacy: bool,
    returned: impl Fn(usize) -> u8,
) {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    let mut keys = Vec::new();
    for (i, &(line, n, base)) in points.iter().enumerate() {
        w.step(&StepRec {
            ip: i as u64,
            fp: base,
            sp: 1,
            line,
            ret_reg: i as u64,
            saved: None,
            flags: returned(i),
            lines: vec![],
        })
        .unwrap();
        keys.push(
            (0..n)
                .map(|d| FrameKey {
                    location: Default::default(),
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
        builder.push(RawPoint::new(&t, i, (fs, 0)));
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
        check_with(&points, case % 5, 2000, true, |i| {
            if i % 3 == 0 {
                tracelog::format::FLAG_RET
            } else {
                0
            }
        });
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
fn a_one_line_callback_keeps_a_step_for_each_call() {
    // Two points a call, the second its return, and no caller between.
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    let points: Vec<(i32, usize, u8)> = [(1, 1, 0), (2, 1, 0)]
        .into_iter()
        .chain((0..6).map(|i| {
            (
                3,
                2,
                if i % 2 == 1 {
                    tracelog::format::FLAG_RET
                } else {
                    0
                },
            )
        }))
        .chain([(4, 1, 0)])
        .collect();
    let mut keys = Vec::new();
    for &(line, n, flags) in &points {
        w.step(&StepRec {
            ip: 1,
            fp: 1,
            sp: 1,
            line,
            ret_reg: 0,
            saved: None,
            flags,
            lines: vec![],
        })
        .unwrap();
        keys.push(
            (0..n)
                .map(|d| FrameKey {
                    location: Default::default(),
                    func: None,
                    name: ["main", "cmp"][d],
                    line,
                    frame_id: FrameId {
                        depth: d as u16,
                        fp: 1 + d as u64,
                    },
                })
                .collect::<Vec<_>>(),
        );
    }
    w.end(0).unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    let mut b = StepBuilder::new("", Limits::legacy());
    for (i, k) in keys.iter().enumerate() {
        b.push(RawPoint::new(&t, i, (k, 0)));
    }
    let (rows, _) = b.finish_with(EndFacts::new(&t, None, false), |_| 0, |_, _| false);
    let raws: Vec<_> = rows.iter().map(|r| r.raw).collect();
    // The last call also shows its return to the recorded caller.
    assert_eq!(raws, [0, 1, 2, 4, 6, 7, 8]);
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
            b.push(RawPoint::new(&t, raw, (&keys, 0)));
            let (r, _) = b.finish_with(EndFacts::new(&t, None, false), |_| 0, |_, _| false);
            rows.push(r[0].clone());
        }
    }
    let last = rows.last().unwrap();
    let mut reject = stream::visible_difference(inp);
    assert!(rows.iter().any(|r| reject(r, last)));
    assert!(!reject(last, last));
}

#[test]
fn a_runaway_recursion_ends_the_trace_with_its_reason() {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    let step = |i: usize| StepRec {
        ip: i as u64,
        fp: 1,
        sp: 1,
        line: 1 + (i % 2) as i32,
        ret_reg: 0,
        saved: None,
        flags: 0,
        lines: vec![],
    };
    let n = MAX_OPEN_CALLS + 50;
    for i in 0..n {
        w.step(&step(i)).unwrap();
    }
    w.end(139).unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    let keys: Vec<FrameKey> = (0..n)
        .map(|d| FrameKey {
            location: Default::default(),
            func: None,
            name: if d == 0 { "main" } else { "down" },
            line: 1 + (d % 2) as i32,
            frame_id: FrameId {
                depth: d as u16,
                fp: (2 * n - d) as u64,
            },
        })
        .collect();
    let run = |limits| {
        let mut b = StepBuilder::new("", limits);
        for i in 0..n {
            b.push(RawPoint::new(&t, i, (&keys[..=i], i)));
        }
        let capped = b.cap_reached();
        let end = EndFacts::new(&t, Some("stack overflow"), false);
        let (rows, label) = b.finish_with(end, |_| 0, |_, _| false);
        (capped, rows, label)
    };
    let (capped, rows, label) = run(Limits::raised());
    assert!(capped);
    assert_eq!(label, Some(Label::TooDeep));
    let last = &rows[rows.len() - 1];
    assert_eq!(last.frames.len(), MAX_OPEN_CALLS);
    assert_eq!((last.event, &last.error), (Event::Call, &None));
    for r in rows.iter() {
        assert!(r
            .frames
            .iter()
            .map(|f| f.frame_id)
            .eq(keys[..r.frames.len()].iter().map(|k| k.frame_id)));
    }

    let (capped, rows, label) = run(Limits::legacy());
    assert!(!capped);
    assert_eq!((rows.len(), label), (2000, Some(Label::TooLong)));
}

#[test]
fn a_run_that_ends_at_an_error_is_not_called_too_long() {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
    let main = |line| FrameKey {
        location: Default::default(),
        func: None,
        name: "main",
        line,
        frame_id: FrameId { depth: 0, fp: 1 },
    };
    for line in 1..=3 {
        w.step(&StepRec {
            ip: 1,
            fp: 1,
            sp: 1,
            line,
            ret_reg: 0,
            saved: None,
            flags: 0,
            lines: vec![],
        })
        .unwrap();
        if line == 2 {
            w.error(4, 0, 0, "uninitialised").unwrap();
        }
    }
    w.max_steps().unwrap();
    let log = w.into_inner();
    let t = Trace::index(&log).unwrap();
    for (limits, label) in [
        (Limits::raised(), None),
        (Limits::legacy(), Some(Label::TooLong)),
    ] {
        let mut b = StepBuilder::new("", limits);
        for i in 0..2 {
            b.push(RawPoint::new(&t, i, (&[main(i as i32 + 1)], 0)));
        }
        let end = EndFacts::new(&t, None, false);
        let (rows, got) = b.finish_with(end, |_| 0, |_, _| false);
        assert_eq!(rows[rows.len() - 1].event, Event::Exception);
        assert_eq!(got, label);
    }
}

/// GCC gives the clean-up of a `{1, 2, 3}` the line of the function's last
/// brace. The function goes on after it, so the brace did not run.
#[test]
fn a_function_that_goes_on_has_not_reached_its_last_brace() {
    let source = "struct S {\n void f() {\n  g();\n }\n};\nint main() {\n a('{');\n while (b) {\n  c(\"}\");\n }\n d();\n}\n";
    let run = |lines: &[i32], limits| {
        let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "x").unwrap();
        for (i, &line) in lines.iter().enumerate() {
            w.step(&StepRec {
                ip: i as u64,
                fp: 1,
                sp: 1,
                line,
                ret_reg: 0,
                saved: None,
                flags: 0,
                lines: vec![],
            })
            .unwrap();
        }
        w.end(0).unwrap();
        let log = w.into_inner();
        let t = Trace::index(&log).unwrap();
        let mut b = StepBuilder::new(source, limits);
        for (i, &line) in lines.iter().enumerate() {
            let key = FrameKey {
                location: Default::default(),
                func: None,
                name: "main",
                line,
                frame_id: FrameId { depth: 0, fp: 1 },
            };
            b.push(RawPoint::new(&t, i, (&[key], 0)));
        }
        let (rows, _) = b.finish_with(EndFacts::new(&t, None, false), |_| 0, |_, _| false);
        rows.iter().map(|r| r.line).collect::<Vec<_>>()
    };
    let lines = [7, 12, 7, 8, 9, 10, 8, 11, 12];
    // Line 10 ends the loop, not the function.
    assert_eq!(run(&lines, Limits::raised()), [7, 8, 9, 10, 8, 11, 12]);
    assert_eq!(run(&lines, Limits::legacy()), lines);
}
