//! A port of every test in `tracer/opt-cpp-backend/test_step_limits.py`
//! (same names, same scenarios) over hand-built `StepRow`s, plus the
//! raw-stream rules of `vg_to_opt_trace.py` over synthetic traces.
//!
//! The Python's `pt(line, locals)` becomes a row plus an explicit `state`
//! value standing for the locals/globals/heap; fingerprints are
//! `steps::fingerprint(row, state)`, which adds the line and frame ids and
//! leaves out stdout and the event, as `step_limits.fingerprint` does.

use engine::frames::{Frame, FrameId};
use engine::steps::{
    apply_step_limits, build_steps, build_steps_with, drop_entry_duplicates, fingerprint,
    fix_call_frames, fix_precall_lines, loop_msg, returns_expr, to_signed32, Event, FrameKey,
    Label, StepRow, StepSequence, DISPLAY_CAP, LOOP_MSG_TEMPLATE, SPIN_RUN, TOO_LONG_MSG,
};
use engine::Trace;
use smallvec::{smallvec, SmallVec};
use tracelog::{Arch, LogWriter, StepRec};

// ---- helpers: the Python's pt / fpt / frame / stackpt / linept ----

fn key(name: &'static str, fp: u64, depth: u16, line: i32) -> FrameKey<'static> {
    FrameKey {
        location: Default::default(),
        func: None,
        name,
        frame_id: FrameId { fp, depth },
        line,
    }
}

fn row(raw: u32, line: i32, event: Event, frames: &[FrameKey<'static>]) -> StepRow<'static> {
    StepRow {
        raw,
        line,
        event,
        frames: frames.iter().copied().collect(),
        frame_source: frames.iter().map(|_| raw).collect(),
        ret_value: None,
        error: None,
        stdout_len: 0,
    }
}

/// `pt(line, locals_, stdout=..., event=...)`: one frame `0xFF`. `state`
/// stands for the locals (equal dicts, equal states).
struct Pt {
    row: StepRow<'static>,
    state: u64,
}

fn pt(line: i32, state: u64) -> Pt {
    pt_ev(line, state, Event::StepLine)
}

fn pt_ev(line: i32, state: u64, event: Event) -> Pt {
    Pt {
        row: row(0, line, event, &[key("main", 0xFF, 0, line)]),
        state,
    }
}

fn pt_out(line: i32, state: u64, stdout_len: u32) -> Pt {
    let mut p = pt(line, state);
    p.row.stdout_len = stdout_len;
    p
}

/// Number the rows (`raw` = index) and fingerprint them by index.
fn limits(pts: Vec<Pt>, max_steps: bool, spin: bool, cap: usize) -> StepSequence<'static> {
    let mut rows = Vec::new();
    let mut fps = Vec::new();
    for (i, mut p) in pts.into_iter().enumerate() {
        p.row.raw = i as u32;
        p.row.frame_source = p.row.frames.iter().map(|_| i as u32).collect();
        fps.push(fingerprint(&p.row, p.state));
        rows.push(p.row);
    }
    apply_step_limits(rows, |r| fps[r.raw as usize], max_steps, spin, cap)
}

fn last_event(s: &StepSequence) -> &'static str {
    s.event_name(s.rows.len() - 1)
}

fn last_msg(s: &StepSequence) -> String {
    s.exception_msg(s.rows.len() - 1).unwrap_or_default()
}

// ---- apply_step_limits ----

#[test]
fn test_empty_list_returned_as_is() {
    let out = limits(vec![], false, false, DISPLAY_CAP);
    assert!(out.rows.is_empty());
    assert_eq!(out.label, None);
}

#[test]
fn test_terminating_trace_is_unchanged() {
    let mut pts = vec![pt(1, 0), pt(2, 1)];
    pts[1].row.event = Event::Return;
    let out = limits(pts, false, false, DISPLAY_CAP);
    assert_eq!(out.rows.len(), 2);
    assert_eq!(last_event(&out), "return");
    assert_eq!(last_msg(&out), "");
}

#[test]
fn test_state_cycle_flagged_as_infinite_loop() {
    // index 0 and index 2 are identical
    let pts = vec![pt(5, 1), pt(6, 2), pt(5, 1)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(out.rows.len(), 3);
    assert_eq!(last_event(&out), "infinite_loop_detected");
    assert!(last_msg(&out).contains("infinite loop"));
    assert!(last_msg(&out).contains('5'));
    assert_eq!(out.label, Some(Label::InfiniteLoop { line: 5 }));
}

#[test]
fn test_stdout_excluded_from_fingerprint() {
    let pts = vec![pt_out(5, 1, 1), pt(6, 2), pt_out(5, 1, 3)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "infinite_loop_detected");
}

#[test]
fn test_adjacent_duplicate_final_state_is_not_a_loop() {
    let pts = vec![pt(1, 0), pt(2, 1), pt(6, 2), pt(6, 2)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "instruction_limit_reached");
    assert!(last_msg(&out).contains("smaller input"));
}

#[test]
fn test_short_run_duplicate_final_state_is_not_a_loop() {
    let pts = vec![pt(1, 0), pt(2, 1), pt(9, 10), pt(9, 10), pt(9, 10)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "instruction_limit_reached");
}

#[test]
fn test_single_line_spin_flagged_via_spin_flag() {
    let pts = vec![pt(1, 0), pt(1, 0)];
    let out = limits(pts, true, true, DISPLAY_CAP);
    assert_eq!(last_event(&out), "infinite_loop_detected");
    assert!(last_msg(&out).contains("infinite loop"));
}

#[test]
fn test_adjacent_pair_without_spin_flag_is_too_long() {
    let pts = vec![pt(1, 0), pt(1, 0)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "instruction_limit_reached");
}

#[test]
fn test_state_repeat_not_flagged_when_terminated_within_budget() {
    let mut pts = vec![pt(5, 1), pt(6, 2), pt(5, 1)];
    pts[2].row.event = Event::Return;
    let out = limits(pts, false, false, DISPLAY_CAP);
    assert_eq!(out.rows.len(), 3);
    assert_eq!(last_event(&out), "return");
    assert_eq!(last_msg(&out), "");
}

#[test]
fn test_same_cycle_flagged_only_when_budget_exhausted() {
    let cyc = || vec![pt(5, 1), pt(6, 2), pt(5, 1)];
    assert_ne!(
        last_event(&limits(cyc(), false, false, DISPLAY_CAP)),
        "infinite_loop_detected"
    );
    assert_eq!(
        last_event(&limits(cyc(), true, false, DISPLAY_CAP)),
        "infinite_loop_detected"
    );
}

#[test]
fn test_long_not_stuck_gets_budget_message() {
    let pts = vec![pt(1, 0), pt(1, 1), pt(1, 2)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "instruction_limit_reached");
    assert!(last_msg(&out).contains("smaller input"));
}

#[test]
fn test_display_ceiling_truncates() {
    let pts = (0..10).map(|n| pt(1, n)).collect();
    let out = limits(pts, false, false, 5);
    assert_eq!(out.rows.len(), 5);
    assert_eq!(last_event(&out), "instruction_limit_reached");
    assert!(last_msg(&out).contains("smaller input"));
}

#[test]
fn test_no_false_positive_on_distinct_states() {
    let mut pts: Vec<Pt> = (0..5).map(|n| pt(1, n)).collect();
    pts[4].row.event = Event::Return;
    let out = limits(pts, false, false, DISPLAY_CAP);
    assert_eq!(out.rows.len(), 5);
    assert_eq!(last_event(&out), "return");
}

#[test]
fn test_cycle_beyond_display_cap_is_instruction_limit() {
    let mut pts: Vec<Pt> = (0..6).map(|n| pt(n as i32, n)).collect();
    pts.push(pt(0, 0)); // repeat of index 0, at index 6
    let out = limits(pts, true, false, 5);
    assert_eq!(out.rows.len(), 5);
    assert_eq!(last_event(&out), "instruction_limit_reached");
    assert!(last_msg(&out).contains("smaller input"));
}

#[test]
fn test_early_call_then_step_line_repeat_is_not_a_loop() {
    let pts = vec![
        pt_ev(12, 1, Event::Call),
        pt_ev(12, 1, Event::StepLine),
        pt(13, 2),
        pt(14, 3),
        pt(20, 4),
    ];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "instruction_limit_reached");
    assert!(last_msg(&out).contains("smaller input"));
    assert_eq!(out.rows.len(), 5);
}

#[test]
fn test_mid_trace_state_repeat_is_not_a_loop_when_final_state_novel() {
    let pts = vec![pt(88, 0), pt(15, 0), pt(88, 0), pt(16, 1), pt(17, 2)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "instruction_limit_reached");
    assert_eq!(out.rows.len(), 5);
}

#[test]
fn test_infinite_loop_flagged_when_final_state_recurs() {
    let pts = vec![pt(1, 0), pt(5, 10), pt(6, 10), pt(5, 10), pt(6, 10)];
    let out = limits(pts, true, false, DISPLAY_CAP);
    assert_eq!(last_event(&out), "infinite_loop_detected");
    assert!(last_msg(&out).contains('6'));
}

#[test]
fn test_fingerprint_differs_on_line_and_matches_on_state() {
    let fp = |p: Pt| fingerprint(&p.row, p.state);
    assert_eq!(fp(pt(1, 0)), fp(pt_out(1, 0, 1)));
    assert_ne!(fp(pt(1, 0)), fp(pt(2, 0)));
    assert_ne!(fp(pt(1, 0)), fp(pt(1, 1)));
}

// ---- drop_entry_duplicates ----

/// `fpt(line, frame, event)`: one frame whose id is `frame`.
fn fpt(line: i32, frame: u64, event: Event) -> StepRow<'static> {
    row(0, line, event, &[key("f", frame, 0, line)])
}

const MAIN: u64 = 0x10;
const FIB1: u64 = 0x20;
const F1: u64 = 0x30;
const F2: u64 = 0x40;
const G1: u64 = 0x50;

fn lines_events(rows: &[StepRow]) -> Vec<(i32, Event)> {
    rows.iter().map(|r| (r.line, r.event)).collect()
}

#[test]
fn test_entry_duplicate_dropped() {
    let pts = vec![
        fpt(6, MAIN, Event::StepLine),
        fpt(1, MAIN, Event::StepLine),
        fpt(1, FIB1, Event::Call),
        fpt(2, FIB1, Event::StepLine),
    ];
    assert_eq!(
        lines_events(&drop_entry_duplicates(pts)),
        vec![(6, Event::StepLine), (1, Event::Call), (2, Event::StepLine)]
    );
}

#[test]
fn test_loop_on_same_line_kept() {
    let pts = vec![fpt(5, MAIN, Event::StepLine), fpt(5, MAIN, Event::StepLine)];
    assert_eq!(drop_entry_duplicates(pts).len(), 2);
}

#[test]
fn test_recursive_call_same_line_kept() {
    let pts = vec![fpt(3, F1, Event::StepLine), fpt(3, F2, Event::Call)];
    assert_eq!(
        lines_events(&drop_entry_duplicates(pts)),
        vec![(3, Event::StepLine), (3, Event::Call)]
    );
}

#[test]
fn test_caller_already_on_callee_line_kept() {
    let pts = vec![
        fpt(1, MAIN, Event::StepLine),
        fpt(1, MAIN, Event::StepLine),
        fpt(1, G1, Event::Call),
    ];
    assert_eq!(drop_entry_duplicates(pts).len(), 3);
}

// ---- fix_call_frames ----

#[test]
fn test_call_frame_takes_the_callee_from_the_next_point() {
    let main = key("main", 0xAD0, 0, 0);
    let caller = key("isEven(int)", 0xAB0, 1, 0);
    let mirror = key("isEven(int)", 0xAB0, 2, 0);
    let callee = key("isOdd(int)", 0xA90, 2, 0);
    let mut pts = vec![
        row(0, 4, Event::StepLine, &[main, caller]),
        row(1, 6, Event::Call, &[main, caller, mirror]),
        row(2, 7, Event::StepLine, &[main, caller, callee]),
    ];
    fix_call_frames(&mut pts);
    let top = pts[1].frames[2];
    assert_eq!(top.name, "isOdd(int)");
    assert_eq!(top.frame_id.to_string(), "0xA90_2");
    // its variables are decoded from the next point
    assert_eq!(pts[1].frame_source.as_slice(), &[1, 1, 2]);
    assert_eq!(&pts[1].frames[..2], &[main, caller]);
    // the next point is left as is
    assert_eq!(pts[2].frame_source.as_slice(), &[2, 2, 2]);
}

#[test]
fn test_callers_loop_local_does_not_reach_the_call_frame() {
    // The mirror's locals (the caller's loop counter) come from the call
    // point itself; the fixed frame is decoded from the next point instead.
    let caller = key("place(int)", 0xAA0, 1, 0);
    let mirror = key("place(int)", 0xAA0, 2, 0);
    let callee = key("place(int)", 0xA70, 2, 0);
    let mut pts = vec![
        row(10, 10, Event::Call, &[caller, mirror]),
        row(11, 11, Event::StepLine, &[caller, callee]),
    ];
    fix_call_frames(&mut pts);
    assert_eq!(pts[0].frames[1], callee);
    assert_eq!(pts[0].frame_source[1], 11);
    assert_eq!(pts[0].frame_source[0], 10);
}

#[test]
fn test_return_value_is_not_copied_back_into_the_call_frame() {
    let caller = key("main", 0xAD0, 0, 0);
    let mirror = key("main", 0xAD0, 1, 0);
    let callee = key("f(int)", 0xA90, 1, 0);
    let mut ret = row(1, 2, Event::Return, &[caller, callee]);
    ret.ret_value = Some(2);
    let mut pts = vec![row(0, 2, Event::Call, &[caller, mirror]), ret];
    fix_call_frames(&mut pts);
    assert_eq!(pts[0].frames[1], callee);
    assert_eq!(pts[0].ret_value, None);
    assert_eq!(pts[1].ret_value, Some(2));
}

#[test]
fn test_call_left_alone_when_the_next_point_is_at_another_depth() {
    let caller = key("main", 0xAD0, 0, 0);
    let mirror = key("main", 0xAD0, 1, 0);
    let mut pts = vec![
        row(0, 2, Event::Call, &[caller, mirror]),
        row(1, 3, Event::StepLine, &[caller]),
    ];
    fix_call_frames(&mut pts);
    assert_eq!(pts[0].frames[1], mirror);
    assert_eq!(pts[0].frame_source[1], 0);
}

// ---- fix_precall_lines ----

/// `linept(line, event, frame_lines)`: frame `i` is `f<i>` with line
/// `frame_lines[i]`.
fn linept(line: i32, event: Event, frame_lines: &[i32]) -> StepRow<'static> {
    const NAMES: [&str; 3] = ["f0", "f1", "f2"];
    let frames: Vec<FrameKey<'static>> = frame_lines
        .iter()
        .enumerate()
        .map(|(i, &l)| key(NAMES[i], 0xF0 + i as u64, i as u16, l))
        .collect();
    row(0, line, event, &frames)
}

fn lines(rows: &[StepRow]) -> Vec<i32> {
    rows.iter().map(|r| r.line).collect()
}

#[test]
fn test_precall_step_takes_the_callers_line() {
    let mut pts = vec![
        linept(5, Event::StepLine, &[5]),
        linept(1, Event::StepLine, &[6]),
        linept(1, Event::Call, &[6, 1]),
        linept(2, Event::StepLine, &[6, 2]),
    ];
    fix_precall_lines(&mut pts);
    assert_eq!(lines(&pts), vec![5, 6, 1, 2]);
}

#[test]
fn test_step_line_without_a_following_call_is_left_alone() {
    let mut pts = vec![
        linept(4, Event::StepLine, &[6, 2]),
        linept(5, Event::StepLine, &[6, 5]),
    ];
    fix_precall_lines(&mut pts);
    assert_eq!(lines(&pts), vec![4, 5]);
}

#[test]
fn test_arm64_shape_is_unchanged() {
    let mut pts = vec![
        linept(6, Event::StepLine, &[6]),
        linept(1, Event::Call, &[6, 2]),
    ];
    fix_precall_lines(&mut pts);
    assert_eq!(lines(&pts), vec![6, 1]);
}

// ---- messages and helpers ----

#[test]
fn messages_are_verbatim() {
    assert_eq!(
        TOO_LONG_MSG,
        "This program runs longer than we can trace. Trace these steps, then try a smaller \
         input to see the rest."
    );
    assert_eq!(
        LOOP_MSG_TEMPLATE,
        "This looks like an infinite loop -- the program keeps returning to the same state \
         around line %d. Check your loop condition."
    );
    assert_eq!(
        loop_msg(42),
        "This looks like an infinite loop -- the program keeps returning to the same state \
         around line 42. Check your loop condition."
    );
    assert_eq!(DISPLAY_CAP, 2000);
    assert_eq!(SPIN_RUN, 8);
}

#[test]
fn return_expr_matches_the_python_regex() {
    // re.search(r'\breturn\b\s*([^;]*);', line) and group(1).strip()
    assert!(returns_expr("  return x;"));
    assert!(returns_expr("if (n <= 1) return n;"));
    assert!(returns_expr("return(a+b);"));
    assert!(!returns_expr("  return;"));
    assert!(!returns_expr("  return  \t ;"));
    assert!(!returns_expr("  return x"));
    assert!(!returns_expr("int returns = 1;"));
    assert!(!returns_expr("noreturn x;"));
    // only the leftmost match counts
    assert!(!returns_expr("if (a) return; else return b;"));
    assert!(returns_expr("x_returned; return y;"));
    assert_eq!(to_signed32(0xFFFF_FFFF), -1);
    assert_eq!(to_signed32(0x1_0000_0007), 7);
    assert_eq!(to_signed32(0x8000_0000), i32::MIN);
}

// ---- raw-stream rules over synthetic traces ----

fn frame(name: &'static str, fp: u64, depth: u16, line: i32) -> Frame<'static> {
    Frame {
        func: None,
        name,
        line,
        pc: 0,
        fp,
        sp: 0,
        cfa: None,
        depth,
        frame_id: FrameId { fp, depth },
        progress: Default::default(),
        vars: SmallVec::new(),
    }
}

type Frames = SmallVec<[Frame<'static>; 16]>;

/// A log of the given (line, ret_reg) steps; `after(i, w)` may write
/// records after step `i`.
fn log(
    steps: &[(i32, u64)],
    mut after: impl FnMut(usize, &mut LogWriter<Vec<u8>>),
    max_steps: bool,
) -> Vec<u8> {
    let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "/tmp/a.out").unwrap();
    for (i, &(line, ret_reg)) in steps.iter().enumerate() {
        w.step(&StepRec {
            ip: 0x40_0000 + i as u64 * 4,
            sp: 0x7000,
            fp: 0x7100,
            line,
            ret_reg,
            saved: None,
            flags: 0,
            lines: vec![],
        })
        .unwrap();
        after(i, &mut w);
    }
    if max_steps {
        w.max_steps().unwrap();
    } else {
        w.end(0).unwrap();
    }
    w.into_inner()
}

/// `while (true);` at line 3: the raw tail repeats one state; dedup
/// collapses it, so only the raw-tail scan can see the spin.
#[test]
fn spin_detected_from_raw_tail() {
    let src = "int main() {\n  int x = 0;\n  while (true);\n}\n";
    let run = |spins: usize| {
        let mut steps = vec![(2, 0)];
        steps.extend(std::iter::repeat_n((3, 0), spins));
        let bytes = log(&steps, |_, _| {}, true);
        let t = Trace::index(&bytes).unwrap();
        let s = build_steps(
            &t,
            |_| -> Frames { smallvec![frame("main", 0x7100, 0, 0)] },
            |r| fingerprint(r, 0),
            src,
        );
        (s.label, s.rows.iter().map(|r| r.line).collect::<Vec<_>>())
    };
    // SPIN_RUN identical non-return points before the faux return
    let (label, lines) = run(SPIN_RUN + 1);
    assert_eq!(label, Some(Label::InfiniteLoop { line: 3 }));
    assert_eq!(lines, vec![2, 3, 3]);
    // a short run is merely too long (no cycle with a body)
    let (label, _) = run(SPIN_RUN - 2);
    assert_eq!(label, Some(Label::TooLong));
}

/// `int g() { return 7; }` called from `main`: the call lookahead deletes
/// g's same-line steps, but never its return, which carries `__return__`.
#[test]
fn one_liner_return_kept() {
    let src = "int g() { return 7; }\nint main() {\n  int x = g();\n  return x;\n}\n";
    let main = |l| frame("main", 0x7100, 0, l);
    let g = frame("g()", 0x70F0, 1, 1);
    let table: Vec<Frames> = vec![
        smallvec![main(3)],
        smallvec![main(3), g.clone()],
        smallvec![main(3), g.clone()],
        smallvec![main(3), g.clone()],
        smallvec![main(3)],
        smallvec![main(4)],
        smallvec![main(4)],
    ];
    let steps = [(3, 0), (1, 0), (1, 0), (1, 7), (3, 7), (4, 7), (4, 7)];
    let bytes = log(&steps, |_, _| {}, false);
    let t = Trace::index(&bytes).unwrap();
    let s = build_steps(&t, |i| table[i].clone(), |r| fingerprint(r, 0), src);
    let got: Vec<(i32, Event, Option<i32>)> = s
        .rows
        .iter()
        .map(|r| (r.line, r.event, r.ret_value))
        .collect();
    assert_eq!(
        got,
        vec![
            (3, Event::StepLine, None),
            (1, Event::Call, None),
            (1, Event::Return, Some(7)),
            (4, Event::StepLine, None),
            (4, Event::Return, Some(7)),
        ]
    );
    assert_eq!(s.label, None);
    // the call row's callee is decoded from the next row's raw step
    assert_eq!(s.rows[1].frame_source.as_slice(), &[1, 3]);
}

/// A libc frame (`???`) between `main` and a user comparator must not drop
/// the comparator's steps (the old tracer named it `qsort_r`).
#[test]
fn interior_unknown_frame_kept() {
    let src = "int cmp() {\n  return 0;\n}\nint main() {\n  qsort();\n}\n";
    let table: Vec<Frames> = vec![
        smallvec![frame("main", 0x7100, 0, 5)],
        smallvec![
            frame("main", 0x7100, 0, 5),
            frame("???", 0x70C0, 1, 0),
            frame("cmp", 0x70A0, 2, 2)
        ],
        smallvec![
            frame("main", 0x7100, 0, 5),
            frame("???", 0x70C0, 1, 0),
            frame("cmp", 0x70A0, 2, 2)
        ],
        smallvec![frame("main", 0x7100, 0, 6)],
    ];
    let bytes = log(&[(5, 0), (2, 0), (2, 0), (6, 0)], |_, _| {}, false);
    let t = Trace::index(&bytes).unwrap();
    let s = build_steps(&t, |i| table[i].clone(), |r| fingerprint(r, 0), src);
    assert!(s
        .rows
        .iter()
        .any(|r| r.frames.last().unwrap().name == "cmp"));
    // an unnamed innermost frame is still bogus
    let mut bad = table.clone();
    bad[1][2].name = "???";
    bad[2][2].name = "???";
    let s = build_steps(&t, |i| bad[i].clone(), |r| fingerprint(r, 0), src);
    assert!(s
        .rows
        .iter()
        .all(|r| r.frames.last().unwrap().name != "???"));
}

/// The first Memcheck error ends the trace on the step that caused it,
/// with the old `ERROR: ... @ 0x..` message; no faux return follows.
#[test]
fn first_error_ends_the_trace() {
    let src = "int main() {\n  int *p = 0;\n  *p = 1;\n  return 0;\n}\n";
    let bytes = log(
        &[(2, 0), (3, 0), (4, 0)],
        |i, w| {
            if i == 1 {
                w.error(2, 4, 0x0, "Invalid write of size 4").unwrap();
            }
        },
        false,
    );
    let t = Trace::index(&bytes).unwrap();
    let s = build_steps_with(
        &t,
        |_| -> Frames { smallvec![frame("main", 0x7100, 0, 0)] },
        |r| fingerprint(r, 0),
        src,
        Some("Process terminating"),
        DISPLAY_CAP,
    );
    assert_eq!(lines(&s.rows), vec![2, 3]);
    assert_eq!(s.event_name(1), "exception");
    assert_eq!(
        s.exception_msg(1).unwrap(),
        "ERROR: Invalid write of size 4 @ 0x0\n(Stopped running after the first error. \
         Please fix your code.)"
    );
}

/// A crash with no Memcheck error (an uncaught exception, `abort()`, a
/// fatal signal) ends on Valgrind's "Process terminating" text as an
/// `exception`, not a faux `return`; the text is ignored for a run that
/// exited 0, as the old pipeline only read it from a failed Valgrind.
#[test]
fn process_terminating_ends_a_crashed_run() {
    let src = "int main() {\n  int x = 1;\n  throw 1;\n}\n";
    let bytes = |code: i32| {
        let mut w = LogWriter::new(Vec::new(), Arch::Arm64, 0, "/tmp/a.out").unwrap();
        for (i, line) in [2, 3].into_iter().enumerate() {
            w.step(&StepRec {
                ip: 0x40_0000 + i as u64 * 4,
                sp: 0x7000,
                fp: 0x7100,
                line,
                ret_reg: 0,
                saved: None,
                flags: 0,
                lines: vec![],
            })
            .unwrap();
        }
        w.end(code).unwrap();
        w.into_inner()
    };
    let msg = "Process terminating with default action of signal 6 (SIGABRT)\n   at 0x1: f";
    let run = |code: i32, end_error: Option<&str>| {
        let b = bytes(code);
        let t = Trace::index(&b).unwrap();
        let s = build_steps_with(
            &t,
            |_| -> Frames { smallvec![frame("main", 0x7100, 0, 0)] },
            |r| fingerprint(r, 0),
            src,
            end_error,
            DISPLAY_CAP,
        );
        let n = s.rows.len();
        (
            lines(&s.rows),
            s.event_name(n - 1),
            s.exception_msg(n - 1),
            s.label,
        )
    };
    assert_eq!(
        run(134, Some(msg)),
        (vec![2, 3], "exception", Some(msg.to_string()), None)
    );
    // without the text, the old pipeline's faux return
    assert_eq!(run(134, None), (vec![2, 3], "return", None, None));
    // a clean exit never takes the text
    assert_eq!(run(0, Some(msg)), (vec![2, 3], "return", None, None));
}
