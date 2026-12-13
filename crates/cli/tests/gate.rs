//! The gate's comparison rules, on hand-made goldens (no Docker).

use cpp_tutor_cli::gate::{compare_goldens, compare_memory, MemVerdict, Verdict};
use cpp_tutor_cli::jsonv::{parse, Json};

/// A one-step golden whose memory has a stack int, a pointer into the heap,
/// and a heap `vector` buffer, all at addresses shifted by `shift`.
fn golden(shift: u64, heap_value: &str, placeholders: bool) -> Json {
    let fp = 0x1FFF000BE0 + shift;
    let r = 0x1FFF000ADC + shift;
    let h = 0x4A5B040 + shift;
    let child = if placeholders {
        r#"{"id":"stack-main-0x@FP_0-v-0","name":"[0]","source":"stack","kind":"scalar","address":null,"type":null,"displayValue":"?","rawValue":null}"#.to_string()
    } else {
        format!(
            r#"{{"id":"stack-main-0x@FP_0-v-0","name":"[0]","source":"stack","kind":"scalar","address":"0x{h:X}","type":"int","displayValue":"{heap_value}","rawValue":["C_DATA","0x{h:X}","int",{heap_value}]}}"#
        )
    };
    let ph = if placeholders {
        r#","placeholders":true"#
    } else {
        ""
    };
    let text = format!(
        r#"{{"steps":[{{"line":5,"event":"step_line","func_name":"main",
        "frames":[{{"func":"main","frame_id":"0x{fp:X}_0"}}],"stdout":"","returns":[],"error":null,"label":null,
        "memory":{{"globals":[],
          "frames":[{{"id":"main_0x{fp:X}_0","name":"main","cells":[
            {{"id":"stack-main-0x{fp:X}_0-r","name":"r","source":"stack","kind":"scalar","address":"0x{r:X}","type":"int","displayValue":"7","rawValue":["C_DATA","0x{r:X}","int",7]}},
            {{"id":"stack-main-0x{fp:X}_0-p","name":"p","source":"stack","kind":"reference","address":"0x{r:X}","type":"int *","displayValue":"-> 0x{h:X}","rawValue":["C_DATA","0x{r:X}","int *","0x{h:X}"],"targetAddress":"0x{h:X}","targetId":"heap-heap-0x{h:X}","unresolved":false}},
            {{"id":"stack-main-0x{fp:X}_0-v","name":"v","source":"stack","kind":"container","address":"0x{r:X}","type":"std::vector<int>","displayValue":"vector[1]","rawValue":null,"length":1{ph},"children":[{child}]}}
          ]}}],
          "heap":[{{"id":"heap-heap-0x{h:X}","name":"0x{h:X}","source":"heap","kind":"array","address":"0x{h:X}","type":"array","displayValue":"int[1]","rawValue":["C_ARRAY","0x{h:X}"],"length":1,"children":[]}}],
          "links":[{{"fromId":"stack-main-0x{fp:X}_0-p","fromName":"p","toId":"heap-heap-0x{h:X}","targetAddress":"0x{h:X}"}}]}}}}]}}"#
    )
    .replace("@FP", &format!("{fp:X}"));
    parse(&text).unwrap()
}

#[test]
fn gate_normalises_shifted_addresses() {
    let a = golden(0, "3", false);
    let b = golden(0x1230, "3", false);
    assert_ne!(a, b);
    let r = compare_goldens(&a, &b, false);
    assert_eq!(r.verdict, Verdict::Ok, "{:?}", r.mem_diffs);
}

#[test]
fn gate_classifies_placeholder_fill_as_improvement() {
    let old = golden(0, "3", true);
    let new = golden(0x40, "3", false);
    let r = compare_goldens(&old, &new, false);
    assert_eq!(r.verdict, Verdict::Improvement, "{:?}", r.mem_diffs);
    assert_eq!(r.label(), "IMPROVEMENT");
    // A scalar "?" filled in, and a key only the new side has.
    let o = parse(r#"{"displayValue":"?","rawValue":null}"#).unwrap();
    let n = parse(r#"{"displayValue":"5","rawValue":5,"note":"x"}"#).unwrap();
    assert!(matches!(compare_memory(&o, &n), MemVerdict::Improvement(p) if p.len() == 3));
}

#[test]
fn gate_flags_value_change_as_diff() {
    let old = golden(0, "3", false);
    let new = golden(0, "4", false);
    let r = compare_goldens(&old, &new, false);
    assert_eq!(r.verdict, Verdict::Diff);
    assert_eq!(r.label(), "DIFF");
    // The reverse of a fill (concrete -> placeholder) is not an improvement.
    let r = compare_goldens(&golden(0, "3", false), &golden(0, "3", true), false);
    assert_eq!(r.verdict, Verdict::Diff);
    // Two old addresses collapsing onto one new address is a difference.
    let o = parse(r#"["0x10", "0x20"]"#).unwrap();
    let n = parse(r#"["0x30", "0x30"]"#).unwrap();
    assert!(matches!(compare_memory(&o, &n), MemVerdict::Diff(_)));
    // A null pointer is not an address: it never pairs with a real one.
    let o = parse(r#"["0x0"]"#).unwrap();
    let n = parse(r#"["0x40"]"#).unwrap();
    assert!(matches!(compare_memory(&o, &n), MemVerdict::Diff(_)));
}

#[test]
fn steps_only_ignores_memory() {
    let r = compare_goldens(&golden(0, "3", false), &golden(0, "4", false), true);
    assert_eq!(r.verdict, Verdict::Ok);
}

#[test]
fn placeholder_cell_fields_are_compared_strictly() {
    // `placeholders: true` exempts the children only: the container's own
    // length/displayValue must still match, and children may not vanish.
    let o = parse(
        r#"{"kind":"container","length":3,"displayValue":"vector[3]","placeholders":true,
            "children":[{"displayValue":"?","rawValue":null}]}"#,
    )
    .unwrap();
    let grown = parse(
        r#"{"kind":"container","length":4,"displayValue":"vector[4]",
            "children":[{"displayValue":"7","rawValue":7}]}"#,
    )
    .unwrap();
    assert!(
        matches!(compare_memory(&o, &grown), MemVerdict::Diff(p) if p.contains(&".displayValue".into()) && p.contains(&".length".into()))
    );
    let vanished = parse(r#"{"kind":"container","length":3,"displayValue":"vector[3]"}"#).unwrap();
    assert!(
        matches!(compare_memory(&o, &vanished), MemVerdict::Diff(p) if p.contains(&".children".into()))
    );
    let filled = parse(
        r#"{"kind":"container","length":3,"displayValue":"vector[3]",
            "children":[{"displayValue":"7","rawValue":7}]}"#,
    )
    .unwrap();
    assert!(matches!(
        compare_memory(&o, &filled),
        MemVerdict::Improvement(_)
    ));
}

#[test]
fn structural_null_is_not_a_placeholder() {
    // `address: null` on an ordinary (summary/synthesized) cell is part of
    // its shape, not a missing value.
    let o = parse(r#"{"displayValue":"...","address":null,"type":null}"#).unwrap();
    let n = parse(r#"{"displayValue":"...","address":"0x10","type":null}"#).unwrap();
    assert!(matches!(compare_memory(&o, &n), MemVerdict::Diff(p) if p == [".address"]));
    // Next to displayValue "?" it is a placeholder.
    let o = parse(r#"{"displayValue":"?","address":null}"#).unwrap();
    let n = parse(r#"{"displayValue":"5","address":"0x10"}"#).unwrap();
    assert!(matches!(compare_memory(&o, &n), MemVerdict::Improvement(_)));
}

// ---- step classes (shapes taken from the real fixtures named) ----

use cpp_tutor_cli::gate::{compare_steps, StepClass, StepCompare, StepRec};
use StepClass::*;

/// A row whose frame ids are a consistent stack (`0x{1000 - 0x30 d}_{d}`).
fn r(line: i64, event: &str, frames: &[&str]) -> StepRec {
    StepRec {
        line,
        event: event.into(),
        func_name: frames.last().unwrap_or(&"").to_string(),
        frames: frames.iter().map(|s| s.to_string()).collect(),
        frame_ids: (0..frames.len())
            .map(|d| format!("0x{:X}_{d}", 0x1000 - 0x30 * d))
            .collect(),
        raw: None,
        stdout: String::new(),
        returns: Vec::new(),
        error: None,
        label: None,
    }
}

/// `r` with the innermost frame id replaced.
fn rid(line: i64, event: &str, frames: &[&str], inner: &str) -> StepRec {
    let mut x = r(line, event, frames);
    *x.frame_ids.last_mut().unwrap() = inner.into();
    x
}

fn classes(c: &StepCompare) -> Vec<Option<StepClass>> {
    c.notes.iter().map(|n| n.class).collect()
}

const M: &[&str] = &["main"];

#[test]
fn identical_steps_are_exact() {
    let s = vec![r(5, "step_line", M), r(6, "return", M)];
    assert!(compare_steps(&s, &s).exact());
}

#[test]
fn s1_duplicate_caller_frame_and_missing_call() {
    // extras/statics_globals: old [main, main] on tick's line; the engine
    // shows main's call-site line, then the call.
    let mt = &["main", "tick()"][..];
    let old = vec![
        r(16, "step_line", M),
        r(11, "step_line", &["main", "main"]),
        r(12, "step_line", mt),
    ];
    let new = vec![
        r(16, "step_line", M),
        r(18, "step_line", M),
        r(11, "call", mt),
        r(12, "step_line", mt),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S1); 3]);
}

#[test]
fn s2_second_record_on_the_callees_first_line() {
    // recursion/fib and subsets-vec: `1 call` (callee id transient) then
    // `1 step_line` at the same depth.
    let f = &["main", "fib(int)"][..];
    let old = vec![
        r(6, "step_line", M),
        rid(1, "call", f, "0x1000_1"),
        r(1, "step_line", f),
        r(2, "step_line", f),
    ];
    let new = vec![r(6, "step_line", M), r(1, "call", f), r(2, "step_line", f)];
    let c = compare_steps(&old, &new);
    assert_eq!(classes(&c), vec![Some(S2)]);
}

#[test]
fn s3_stale_callee_step_and_shielded_call_site_step() {
    // recursion/fib: after a return to line 4 one frame up, the old trace
    // has `4` (stale PC still in the callee) and then the caller's
    // call-site line 3, before the real `4` and the return.
    let f2 = &["main", "fib(int)", "fib(int)"][..];
    let f3 = &["main", "fib(int)", "fib(int)", "fib(int)"][..];
    let old = vec![
        r(3, "step_line", f2),
        r(1, "call", f3),
        r(4, "return", f3),
        r(4, "step_line", f2),
        r(3, "step_line", f2),
        r(4, "step_line", f2),
        r(4, "return", f2),
    ];
    let new = vec![
        r(3, "step_line", f2),
        r(1, "call", f3),
        r(4, "return", f3),
        r(4, "step_line", f2),
        r(4, "return", f2),
    ];
    let c = compare_steps(&old, &new);
    assert_eq!(classes(&c), vec![Some(S3); 2]);
    assert_eq!(
        c.notes.iter().map(|n| n.old).collect::<Vec<_>>(),
        vec![Some(3), Some(4)]
    );

    // dp/frog-jump: the stale row names the callee at main's frame id.
    let fj = &["main", "frogJump"][..];
    let old = vec![
        r(25, "step_line", M),
        r(5, "call", fj),
        r(21, "return", fj),
        r(21, "step_line", &["frogJump"]),
        r(25, "step_line", M),
        r(26, "step_line", M),
    ];
    let new = vec![
        r(25, "step_line", M),
        r(5, "call", fj),
        r(21, "return", fj),
        r(26, "step_line", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S3); 2]);

    // The stale row must carry the caller's frame ids: with another id it
    // is not S3.
    let mut odd = old.clone();
    odd[3].frame_ids = vec!["0x2000_0".into()];
    assert!(compare_steps(&odd, &new).unclassified().count() > 0);
}

#[test]
fn s3b_partial_evidence() {
    // recursion/nqueens: only the caller's call-site step survived (no X).
    let p = &["main", "place(int)"][..];
    let po = &["main", "place(int)", "ok(int, int)"][..];
    let pp = &["main", "place(int)", "place(int)"][..];
    let old = vec![
        r(13, "step_line", p),
        r(3, "call", po),
        r(9, "return", po),
        r(13, "step_line", p),
        r(10, "call", pp),
    ];
    let new = vec![
        r(13, "step_line", p),
        r(3, "call", po),
        r(9, "return", po),
        r(10, "call", pp),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S3b)]);

    // An X row whose callee name sits at the caller's id, with no Y.
    let fj = &["main", "frogJump"][..];
    let old = vec![
        r(25, "step_line", M),
        r(5, "call", fj),
        r(21, "return", fj),
        r(21, "step_line", &["frogJump"]),
        r(26, "step_line", M),
    ];
    let new = vec![
        r(25, "step_line", M),
        r(5, "call", fj),
        r(21, "return", fj),
        r(26, "step_line", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S3b)]);
}

#[test]
fn s4_needs_an_old_frame_id_change() {
    // extras/loops_returns: line 5 is missing in the old trace right after
    // the prologue row with the transient id.
    let old = vec![
        rid(4, "step_line", M, "0xBE0_0"),
        r(6, "step_line", M),
        r(7, "step_line", M),
    ];
    let new = vec![
        r(4, "step_line", M),
        r(5, "step_line", M),
        r(6, "step_line", M),
        r(7, "step_line", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S4)]);

    // An extra step on another line between two [main] rows with the same
    // frame ids is not explained by the continuity filter.
    let old = vec![
        r(4, "step_line", M),
        r(6, "step_line", M),
        r(7, "step_line", M),
    ];
    let new = vec![
        r(4, "step_line", M),
        r(9, "step_line", M),
        r(6, "step_line", M),
        r(7, "step_line", M),
    ];
    let c = compare_steps(&old, &new);
    assert_eq!(classes(&c), vec![None]);
}

#[test]
fn s4b_last_line_step_merged_into_the_old_return() {
    // extras/loops_returns: main's `}` step before its return.
    let old = vec![r(10, "step_line", M), r(11, "return", M)];
    let new = vec![
        r(10, "step_line", M),
        r(11, "step_line", M),
        r(11, "return", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S4b)]);
    // Not before a return on another line.
    let new = vec![
        r(10, "step_line", M),
        r(12, "step_line", M),
        r(11, "return", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![None]);
    // Not a repeat of the line of the aligned row before it.
    let old = vec![r(11, "step_line", M), r(11, "return", M)];
    let new = vec![
        r(11, "step_line", M),
        r(11, "step_line", M),
        r(11, "return", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![None]);
    // Not when the return is in another frame (different frame ids).
    let old = vec![r(10, "step_line", M), r(11, "return", M)];
    let new = vec![
        r(10, "step_line", M),
        rid(11, "step_line", M, "0x2000_0"),
        r(11, "return", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![None]);
}

#[test]
fn s5_main_prologue_twice() {
    let old = vec![
        rid(2, "step_line", M, "0xBE0_0"),
        r(2, "step_line", M),
        r(3, "step_line", M),
    ];
    let new = vec![r(2, "step_line", M), r(3, "step_line", M)];
    let c = compare_steps(&old, &new);
    assert_eq!(classes(&c), vec![Some(S5)]);
    assert_eq!(c.notes[0].old, Some(0));
    // Same ids: a real repeated row, not the prologue.
    let old = vec![
        r(2, "step_line", M),
        r(2, "step_line", M),
        r(3, "step_line", M),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![None]);
}

#[test]
fn s6_libc_frame_names() {
    // extras/qsort_cb: Valgrind named libc frames, the engine says `???`.
    let old = vec![r(
        4,
        "step_line",
        &["main", "qsort_r", "msort_with_tmp.part.0", "cmp"],
    )];
    let new = vec![r(4, "step_line", &["main", "???", "???", "cmp"])];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S6)]);
    // A user function never matches `???`.
    let old = vec![r(4, "step_line", &["main", "helper", "cmp"])];
    let new = vec![
        r(4, "step_line", &["main", "???", "cmp"]),
        r(5, "step_line", &["main", "helper"]),
    ];
    assert!(compare_steps(&old, &new).unclassified().count() > 0);
}

#[test]
fn s7_first_call_shift() {
    // recursion/graph-dfs: the old call lands one row late.
    let d = &["main", "dfs(int)"][..];
    let old = vec![
        r(17, "step_line", M),
        r(10, "step_line", M),
        r(11, "call", d),
        r(12, "step_line", d),
    ];
    let new = vec![
        r(17, "step_line", M),
        r(10, "call", d),
        r(11, "step_line", d),
        r(12, "step_line", d),
    ];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S7); 4]);
}

#[test]
fn s8_call_func_name_names_the_caller() {
    // recursion/mutual.
    let e = &["main", "isEven(int)"][..];
    let mut oc = r(2, "call", e);
    oc.func_name = "main".into();
    let c = compare_steps(
        &[r(11, "step_line", M), oc.clone()],
        &[r(11, "step_line", M), r(2, "call", e)],
    );
    assert_eq!(classes(&c), vec![Some(S8)]);
    // Any other func_name difference stays a DIFF.
    oc.func_name = "other".into();
    let c = compare_steps(
        &[r(11, "step_line", M), oc],
        &[r(11, "step_line", M), r(2, "call", e)],
    );
    assert_eq!(classes(&c), vec![None]);
}

#[test]
fn s9_step_line_before_the_exception() {
    // ub/invalid-read.
    let mut exc = r(4, "exception", M);
    exc.error = Some("ERROR: Invalid read of size 4".into());
    let old = vec![r(3, "step_line", M), r(4, "step_line", M), exc.clone()];
    let new = vec![r(3, "step_line", M), exc];
    assert_eq!(classes(&compare_steps(&old, &new)), vec![Some(S9)]);
}

#[test]
fn unexplained_rows_stay_unclassified() {
    let old = vec![
        r(4, "step_line", M),
        r(5, "step_line", M),
        r(6, "return", M),
    ];
    let new = vec![
        r(4, "step_line", M),
        r(7, "step_line", M),
        r(6, "return", M),
    ];
    let c = compare_steps(&old, &new);
    assert_eq!(c.unclassified().count(), 2);
    // A value difference on an aligned pair is never a class.
    let mut n2 = old.clone();
    n2[1].stdout = "x".into();
    assert_eq!(compare_steps(&old, &n2).unclassified().count(), 1);
}

#[test]
fn a_filled_return_value_is_an_improvement() {
    // stl/tree: main's `return m.size() + ...;` on the line before `}`.
    let old = vec![r(8, "step_line", M), r(9, "return", M)];
    let mut new = old.clone();
    new[1].returns = vec![(0, "12".into())];
    let c = compare_steps(&old, &new);
    assert!(c.notes.is_empty());
    assert_eq!(c.improvements.len(), 1);
    // The reverse is a difference.
    assert_eq!(compare_steps(&new, &old).unclassified().count(), 1);
}

// ---- memory classes ----

mod mem_classes {
    use cpp_tutor_cli::gate::{classify_memory, is_ctor, MemClass, MemFacts, StepClass};
    use cpp_tutor_cli::jsonv::{parse, Json};
    use std::collections::{HashMap, HashSet};

    /// A scalar stack cell of frame `fid`.
    fn cell(fid: &str, name: &str, addr: &str, dv: &str) -> String {
        format!(
            r#"{{"id":"stack-{fid}-{name}","name":"{name}","source":"stack","kind":"scalar","address":"{addr}","type":"int","displayValue":"{dv}","rawValue":["C_DATA","{addr}","int","{dv}"]}}"#
        )
    }

    /// A reference cell pointing at heap block `h`.
    fn ptr(fid: &str, name: &str, addr: &str, h: &str) -> String {
        format!(
            r#"{{"id":"stack-{fid}-{name}","name":"{name}","source":"stack","kind":"reference","address":"{addr}","type":"pointer","displayValue":"-> {h}","rawValue":["C_DATA","{addr}","pointer","{h}"],"targetAddress":"{h}","targetId":"heap-heap-{h}","unresolved":false}}"#
        )
    }

    fn block(h: &str) -> String {
        format!(
            r#"{{"id":"heap-heap-{h}","name":"{h}","source":"heap","kind":"array","address":"{h}","type":"array","displayValue":"int[1]","rawValue":["C_ARRAY","{h}",["C_DATA","{h}","int",1]],"length":1,"children":[{{"id":"heap-heap-{h}--0-","name":"[0]","source":"heap","kind":"scalar","address":"{h}","type":"int","displayValue":"1","rawValue":["C_DATA","{h}","int",1]}}]}}"#
        )
    }

    fn link(from: &str, name: &str, h: &str) -> String {
        format!(
            r#"{{"fromId":"{from}","fromName":"{name}","toId":"heap-heap-{h}","targetAddress":"{h}"}}"#
        )
    }

    /// A step: `frames` are (name, id, cells).
    fn step(
        line: u32,
        event: &str,
        frames: &[(&str, &str, Vec<String>)],
        heap: &[String],
        links: &[String],
    ) -> Json {
        let fr: Vec<String> = frames
            .iter()
            .map(|(n, id, cs)| {
                format!(r#"{{"id":"{id}","name":"{n}","cells":[{}]}}"#, cs.join(","))
            })
            .collect();
        let names: Vec<String> = frames
            .iter()
            .map(|(n, id, _)| format!(r#"{{"func":"{n}","frame_id":"{}"}}"#, &id[n.len() + 1..]))
            .collect();
        parse(&format!(
            r#"{{"line":{line},"event":"{event}","func_name":"","frames":[{}],"stdout":"","returns":[],"error":null,"label":null,
            "memory":{{"globals":[],"frames":[{}],"heap":[{}],"links":[{}]}}}}"#,
            names.join(","),
            fr.join(","),
            heap.join(","),
            links.join(",")
        ))
        .unwrap()
    }

    fn classify(
        old: &[Json],
        new: &[Json],
        a: usize,
        b: usize,
        cls: &[(usize, StepClass)],
    ) -> Option<Vec<MemClass>> {
        classify_with(old, new, a, b, cls, &HashSet::new())
    }

    fn classify_with(
        old: &[Json],
        new: &[Json],
        a: usize,
        b: usize,
        cls: &[(usize, StepClass)],
        user: &HashSet<String>,
    ) -> Option<Vec<MemClass>> {
        let old_class: HashMap<usize, StepClass> = cls.iter().copied().collect();
        classify_memory(
            a,
            b,
            &MemFacts {
                old,
                new,
                old_class: &old_class,
                user,
            },
        )
    }

    const M: &str = "main_0x1FFF000AC0_0";

    #[test]
    fn constructor_names() {
        assert!(is_ctor("ListNode::ListNode(int)"));
        assert!(is_ctor("Box<int>::Box()"));
        assert!(is_ctor("ns::A::A(int, int)"));
        assert!(!is_ctor("ListNode::size() const"));
        assert!(!is_ctor("main"));
        assert!(!is_ctor("fib(int)"));
    }

    #[test]
    fn v7_only_corrects_the_rounded_words_and_checks_the_second_word() {
        let row = |line, rounded, clear: Option<usize>, other| {
            let bits = (0..70)
                .map(|i| {
                    let bit = if rounded {
                        matches!(i, 7 | 8)
                    } else {
                        Some(i) != clear
                    };
                    format!(r#"{{"type":"bool","displayValue":"{bit}","rawValue":{bit}}}"#)
                })
                .collect::<Vec<_>>()
                .join(",");
            let big = format!(
                r#"{{"name":"big","containerKind":"vector","elementType":"bool","children":[{bits}]}}"#
            );
            step(
                line,
                "step_line",
                &[("main", M, vec![big, cell(M, "n", "0x1234", other)])],
                &[],
                &[],
            )
        };
        for (line, cleared) in [(7, None), (8, Some(65))] {
            let old = [row(line, true, None, "1")];
            let check = |clear, other| classify(&old, &[row(line, false, clear, other)], 0, 0, &[]);
            assert_eq!(check(cleared, "1").unwrap()[0].name(), "V7");
            assert_eq!(check(Some(64), "1"), None);
            assert_eq!(check(cleared, "2"), None);
        }
    }

    /// V1: a constructor frame with no old cells loses its new cells, the
    /// heap block only `this` reaches, and the link; anything else stays.
    #[test]
    fn v1_constructor_frame() {
        let c = "ListNode::ListNode(int)_0x1FFF000A90_1";
        let old = [step(
            5,
            "call",
            &[
                ("main", M, vec![cell(M, "n", "0x1FFF000ADC", "1")]),
                ("ListNode::ListNode(int)", c, vec![]),
            ],
            &[],
            &[],
        )];
        let this = format!("stack-{c}-this");
        let new = [step(
            5,
            "call",
            &[
                ("main", M, vec![cell(M, "n", "0x1FFF000ADC", "1")]),
                (
                    "ListNode::ListNode(int)",
                    c,
                    vec![ptr(c, "this", "0x1FFF000A98", "0x4E53080")],
                ),
            ],
            &[block("0x4E53080")],
            &[link(&this, "this", "0x4E53080")],
        )];
        assert_eq!(classify(&old, &new, 0, 0, &[]), Some(vec![MemClass::V1]));
        // Not a constructor: a difference.
        let f = "make(int)_0x1FFF000A90_1";
        let old = [step(
            5,
            "call",
            &[("main", M, vec![]), ("make(int)", f, vec![])],
            &[],
            &[],
        )];
        let new = [step(
            5,
            "call",
            &[
                ("main", M, vec![]),
                ("make(int)", f, vec![cell(f, "v", "0x1FFF000A94", "3")]),
            ],
            &[],
            &[],
        )];
        assert_eq!(classify(&old, &new, 0, 0, &[]), None);
        // A value change elsewhere is still a difference.
        let old = [step(
            5,
            "call",
            &[
                ("main", M, vec![cell(M, "n", "0x1FFF000ADC", "1")]),
                ("ListNode::ListNode(int)", c, vec![]),
            ],
            &[],
            &[],
        )];
        let new = [step(
            5,
            "call",
            &[
                ("main", M, vec![cell(M, "n", "0x1FFF000ADC", "2")]),
                (
                    "ListNode::ListNode(int)",
                    c,
                    vec![cell(c, "v", "0x1FFF000A94", "1")],
                ),
            ],
            &[],
            &[],
        )];
        assert_eq!(classify(&old, &new, 0, 0, &[]), None);
    }

    /// V2: an old cell at a stale address, shown at the engine's address on
    /// an old neighbouring row.
    #[test]
    fn v2_stale_address() {
        let row = |addr: &str, dv: &str| {
            step(
                2,
                "step_line",
                &[("main", M, vec![cell(M, "p", addr, dv)])],
                &[],
                &[],
            )
        };
        let old = [
            row("0x1FFF000AD8", "<UNALLOCATED>"),
            row("0x1FFF000AB8", "<UNALLOCATED>"),
            row("0x1FFF000AD8", "5"),
        ];
        let new = [
            row("0x1FFF000AD8", "<UNALLOCATED>"),
            row("0x1FFF000AD8", "<UNINITIALIZED>"),
            row("0x1FFF000AD8", "5"),
        ];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V2]));
        // The engine's value matches neither the neighbour nor the
        // allocated-but-unset reading: a difference.
        let bad = [
            row("0x1FFF000AD8", "<UNALLOCATED>"),
            row("0x1FFF000AD8", "7"),
            row("0x1FFF000AD8", "5"),
        ];
        assert_eq!(classify(&old, &bad, 1, 1, &[]), None);
        // Garbage at a stale address: the engine's cell equals the
        // neighbour's.
        let old_g = [row("0x1FFF000AD8", "5"), row("0x1FFF000AB8", "-99")];
        let new_g = [row("0x1FFF000AD8", "5"), row("0x1FFF000AD8", "5")];
        assert_eq!(
            classify(&old_g, &new_g, 1, 1, &[]),
            Some(vec![MemClass::V2])
        );
        // No neighbour shows the engine's address: a difference.
        let old = [row("0x1FFF000AB8", "<UNALLOCATED>")];
        let new = [row("0x1FFF000AD8", "<UNINITIALIZED>")];
        assert_eq!(classify(&old, &new, 0, 0, &[]), None);
    }

    /// V3: the innermost frame differs only by cells on one side.
    #[test]
    fn v3_block_scope() {
        let f = "ok(int, int)_0x1FFF000A90_1";
        let mk = |ev: &str, cells: Vec<String>| {
            step(
                9,
                ev,
                &[("main", M, vec![]), ("ok(int, int)", f, cells)],
                &[],
                &[],
            )
        };
        let i = || cell(f, "i", "0x1FFF000A6C", "0");
        let r = |v: &str| cell(f, "r", "0x1FFF000A5C", v);
        let j = || cell(f, "j", "0x1FFF000A60", "2");
        // Old has `i` at the `}` return, as on its previous row (stale pc).
        let old = [
            mk("step_line", vec![i(), r("1")]),
            mk("return", vec![i(), r("1")]),
        ];
        let new = [
            mk("step_line", vec![i(), r("1")]),
            mk("return", vec![r("1")]),
        ];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V3]));
        // No adjacent old row with that variable set: a difference.
        let lone = [
            mk("step_line", vec![r("1")]),
            mk("return", vec![i(), r("1")]),
        ];
        // (The engine's previous row has none either; had it shown `i`,
        // the old row would be V3d's chained stale PC.)
        let new_lone = [mk("step_line", vec![r("1")]), mk("return", vec![r("1")])];
        assert_eq!(classify(&lone, &new_lone, 1, 1, &[]), None);
        assert_eq!(classify(&lone, &new, 1, 1, &[]), Some(vec![MemClass::V3d]));
        // The engine shows a block local the old row left out, which the
        // next old row shows.
        let old = [
            mk("step_line", vec![i(), r("1")]),
            mk("step_line", vec![j(), i(), r("1")]),
        ];
        let wide = [mk("step_line", vec![j(), i(), r("1")])];
        assert_eq!(classify(&old, &wide, 0, 0, &[]), Some(vec![MemClass::V3]));
        // Extra cells on both sides: a difference.
        let old = [
            mk("step_line", vec![i(), r("1")]),
            mk("return", vec![i(), r("1")]),
        ];
        let new = [mk("step_line", vec![]), mk("return", vec![j(), r("1")])];
        assert_eq!(classify(&old, &new, 1, 1, &[]), None);
        // An extra cell after the shared ones (not a block local): a difference.
        let x = || cell(f, "x", "0x1FFF000A60", "2");
        let old2 = [
            mk("step_line", vec![r("1"), x()]),
            mk("return", vec![r("1"), x()]),
        ];
        let new2 = [mk("step_line", vec![r("1")]), mk("return", vec![r("1")])];
        assert_eq!(classify(&old2, &new2, 1, 1, &[]), None);
        // A shared cell whose value differs: a difference.
        let old = [
            mk("step_line", vec![i(), r("1")]),
            mk("return", vec![i(), r("1")]),
        ];
        let new = [mk("step_line", vec![]), mk("return", vec![r("2")])];
        assert_eq!(classify(&old, &new, 1, 1, &[]), None);
        // The other side has only `__return__`: a difference (main's
        // function-scope locals are not block locals).
        let rv = || cell(f, "__return__", "<register>", "0");
        let old = [mk("step_line", vec![]), mk("return", vec![rv()])];
        let new = [mk("step_line", vec![]), mk("return", vec![r("1"), rv()])];
        assert_eq!(classify(&old, &new, 1, 1, &[]), None);
    }

    /// V4: a call row's callee copied from the old S2 row.
    #[test]
    fn v4_callee_from_s2_row() {
        let f = "fib(int)_0x1FFF000A90_1";
        let mk = |line, ev, dv: &str| {
            step(
                line,
                ev,
                &[
                    ("main", M, vec![]),
                    ("fib(int)", f, vec![cell(f, "n", "0x1FFF000ABC", dv)]),
                ],
                &[],
                &[],
            )
        };
        let old = [
            mk(1, "call", "<UNINITIALIZED>"),
            mk(1, "step_line", "<UNINITIALIZED>"),
            mk(2, "step_line", "4"),
        ];
        let new = [mk(1, "call", "4"), mk(2, "step_line", "4")];
        assert_eq!(
            classify(&old, &new, 0, 0, &[(1, StepClass::S2)]),
            Some(vec![MemClass::V4])
        );
        // Without the S2 row: a difference.
        assert_eq!(classify(&old, &new, 0, 0, &[]), None);
        // The engine's callee is not what the old row after the S2 run
        // shows: a difference.
        let wrong = [mk(1, "call", "7"), mk(2, "step_line", "4")];
        assert_eq!(classify(&old, &wrong, 0, 0, &[(1, StepClass::S2)]), None);
    }

    /// V5: between a return and the next call, the old row shows the next
    /// call's state and the engine's row the state right after the return.
    #[test]
    fn v5_post_return_landing() {
        let g = "insert(int)_0x1FFF000A90_1";
        let mk = |line, ev, i: &str, callee: bool| {
            let mut fr = vec![("main", M, vec![cell(M, "i", "0x1FFF000ACC", i)])];
            if callee {
                fr.push(("insert(int)", g, vec![cell(g, "v", "0x1FFF000A9C", "5")]));
            }
            step(line, ev, &fr, &[], &[])
        };
        let old = [
            mk(14, "return", "0", true),
            mk(27, "step_line", "1", false),
            mk(9, "call", "1", true),
        ];
        let new = [
            mk(14, "return", "0", true),
            mk(27, "step_line", "0", false),
            mk(9, "call", "1", true),
        ];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V5]));
        // Old row not equal to the next call's state: a difference.
        let old = [
            mk(14, "return", "0", true),
            mk(27, "step_line", "2", false),
            mk(9, "call", "1", true),
        ];
        assert_eq!(classify(&old, &new, 1, 1, &[]), None);
    }

    /// S5m: the engine's first row is the old S5 row 0's state.
    #[test]
    fn s5m_prologue_row() {
        let mk = |id: &str, dv: &str| {
            step(
                2,
                "step_line",
                &[("main", id, vec![cell(id, "s", "0x1FFF000AB4", dv)])],
                &[],
                &[],
            )
        };
        let old = [
            mk("main_0x1FFF000BE0_0", "<UNALLOCATED>"),
            mk(M, "<UNINITIALIZED>"),
        ];
        let new = [mk(M, "<UNALLOCATED>")];
        assert_eq!(
            classify(&old, &new, 1, 0, &[(0, StepClass::S5)]),
            Some(vec![MemClass::S5])
        );
        assert_eq!(classify(&old, &new, 1, 0, &[]), None);
    }

    /// S6m: a libc frame the engine names `???`.
    #[test]
    fn s6m_libc_frame() {
        let old = [step(
            4,
            "step_line",
            &[
                ("main", M, vec![]),
                ("qsort_r", "qsort_r_0x1FFF000A50_1", vec![]),
            ],
            &[],
            &[],
        )];
        let new = [step(
            4,
            "step_line",
            &[("main", M, vec![]), ("???", "???_0x1FFF000A50_1", vec![])],
            &[],
            &[],
        )];
        assert_eq!(classify(&old, &new, 0, 0, &[]), Some(vec![MemClass::S6]));
        // Never a user function: a DWARF subprogram the engine failed to
        // name is a real difference.
        let user: HashSet<String> = ["qsort_r".to_string()].into();
        assert_eq!(classify_with(&old, &new, 0, 0, &[], &user), None);
    }

    /// V3b: the engine's frame leads with a loop variable (uninitialised)
    /// that the old row lists later or not at all, and the next old row
    /// lists it in its leading block group.
    #[test]
    fn v3b_loop_header() {
        let m = |line, cells: Vec<String>| step(line, "step_line", &[("main", M, cells)], &[], &[]);
        let a = |dv: &str| cell(M, "a", "0x1FFF000A7C", dv);
        let k = || cell(M, "k", "0x1FFF000A78", "<UNINITIALIZED>");
        let t = || cell(M, "T", "0x1FFF000A84", "8");
        let old = [
            m(8, vec![t()]),
            m(9, vec![t()]),
            m(10, vec![k(), a("1"), t()]),
        ];
        let new = [m(8, vec![t()]), m(9, vec![a("<UNINITIALIZED>"), t()])];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V3b]));
        // The old row lists it among the trailing keys: still V3b.
        let trailing = [
            m(8, vec![t(), a("<UNINITIALIZED>")]),
            m(9, vec![t(), a("<UNINITIALIZED>")]),
            m(10, vec![k(), a("1"), t()]),
        ];
        assert_eq!(
            classify(&trailing, &new, 1, 1, &[]),
            Some(vec![MemClass::V3b])
        );
        // Already initialised on the engine's side: a difference.
        let set = [m(8, vec![t()]), m(9, vec![a("1"), t()])];
        assert_eq!(classify(&old, &set, 1, 1, &[]), None);
        // The next old row never reaches the block: a difference.
        let stuck = [m(8, vec![t()]), m(9, vec![t()]), m(10, vec![t()])];
        assert_eq!(classify(&stuck, &new, 1, 1, &[]), None);
        // The next old row lists it after the rest: a difference.
        let late = [m(8, vec![t()]), m(9, vec![t()]), m(10, vec![t(), a("1")])];
        assert_eq!(classify(&late, &new, 1, 1, &[]), None);
        // Another cell differs too: a difference.
        let other = [
            m(8, vec![t()]),
            m(
                9,
                vec![a("<UNINITIALIZED>"), cell(M, "T", "0x1FFF000A84", "9")],
            ),
        ];
        assert_eq!(classify(&old, &other, 1, 1, &[]), None);
    }

    /// An SSO string's union: `_M_local_buf` (`h`, `i`, NUL, undefined…)
    /// and `_M_allocated_capacity` reading the same eight bytes.
    fn sso(cap: &str, b2: &str) -> Json {
        let mut chars = vec![
            r#"["C_DATA","0x1FFF000A10","char",104]"#.to_string(),
            r#"["C_DATA","0x1FFF000A11","char",105]"#.to_string(),
            format!(r#"["C_DATA","0x1FFF000A12","char",{b2}]"#),
        ];
        for i in 3..16 {
            chars.push(format!(
                r#"["C_DATA","0x1FFF000A1{i:X}","char","<UNINITIALIZED>"]"#
            ));
        }
        parse(&format!(
            r#"{{"frames":[{{"id":"main","name":"main","cells":[{{"id":"stack-main-s","name":"s","rawValue":["C_STRUCT","0x1FFF000A10","<anonymous>",["_M_local_buf",["C_ARRAY","0x1FFF000A10",{}]],["_M_allocated_capacity",["C_DATA","0x1FFF000A10","size_type",{cap}]]]}}]}}]}}"#,
            chars.join(",")
        ))
        .unwrap()
    }

    /// V6: a partly defined word whose undefined bytes differ compares
    /// equal (and is reported); a defined byte that differs does not.
    #[test]
    fn v6_undefined_byte_garbage() {
        use cpp_tutor_cli::gate::{compare_memory_v6, MemVerdict};
        // "hi\0" + per-run garbage in the undefined bytes (as JSON doubles).
        let a = sso("1325893631592130920", "0");
        let b = sso("3774697797727578472", "0");
        let (v, g) = compare_memory_v6(&a, &b);
        assert_eq!(v, MemVerdict::Same);
        assert_eq!(g.len(), 1);
        // Exact (below 2^53): undefined byte 3 differs, fine; defined byte 1
        // differs too ('i' -> 'j'), a difference.
        let (x, _) = compare_memory_v6(&sso("16804200", "0"), &sso("33581416", "0"));
        assert_eq!(x, MemVerdict::Same);
        let c = sso("33581672", "0");
        assert!(matches!(
            compare_memory_v6(&sso("16804200", "0"), &c).0,
            MemVerdict::Diff(_)
        ));
        // The undefined bytes are defined on one side: a difference.
        let d = sso("3774697797727578472", "1");
        assert!(matches!(compare_memory_v6(&a, &d).0, MemVerdict::Diff(_)));
    }

    /// A `set<int>` cell: real children (`ph` false) or `?` placeholders.
    fn set_cell(fid: &str, name: &str, addr: &str, len: usize, ph: bool) -> String {
        let kids: Vec<String> = (0..len)
            .map(|i| {
                if ph {
                    format!(r#"{{"id":"stack-{fid}-{name}/{i}","name":"[{i}]","source":"stack","kind":"scalar","address":null,"type":null,"displayValue":"?","rawValue":null}}"#)
                } else {
                    format!(r#"{{"id":"stack-{fid}-{name}-{i}","name":"[{i}]","source":"heap","kind":"scalar","address":"0x4E5300{i}","type":"int","displayValue":"{i}","rawValue":["C_DATA","0x4E5300{i}","int",{i}]}}"#)
                }
            })
            .collect();
        let extra = if ph {
            r#","placeholders":true"#
        } else {
            r#","elementType":"int""#
        };
        format!(
            r#"{{"id":"stack-{fid}-{name}","name":"{name}","source":"stack","kind":"container","address":"{addr}","type":"set<int>","displayValue":"set<int> · {len}","children":[{}],"length":{len},"containerKind":"set"{extra}}}"#,
            kids.join(",")
        )
    }

    /// Stale-FP garbage: a set with an unknown count.
    fn set_unknown(fid: &str, name: &str, addr: &str) -> String {
        format!(
            r#"{{"id":"stack-{fid}-{name}","name":"{name}","source":"stack","kind":"container","address":"{addr}","type":"set<int>","displayValue":"set<int> · ?","containerKind":"set","placeholders":true}}"#
        )
    }

    fn with_return(j: Json, v: i64) -> Json {
        parse(&j.to_text().replace(
            r#""returns":[]"#,
            &format!(r#""returns":[{{"depth":0,"value":{v}}}]"#),
        ))
        .unwrap()
    }

    /// V2d: main's `return` row read at a stale frame pointer (old frame id
    /// differs from the row before) after the destructors freed the set's
    /// nodes: the engine shows the real slots, the set as placeholders.
    #[test]
    fn v2d_stale_fp_return_after_destructors() {
        const S: &str = "main_0x1FFF000BE0_0";
        let before = step(
            9,
            "step_line",
            &[(
                "main",
                M,
                vec![
                    set_cell(M, "s", "0x1FFF0009E0", 2, false),
                    cell(M, "n", "0x1FFF0009F0", "3"),
                ],
            )],
            &[],
            &[],
        );
        let ret_old = |n_addr: &str| {
            step(
                9,
                "return",
                &[(
                    "main",
                    S,
                    vec![
                        set_unknown(S, "s", "0x1FFF000B40"),
                        cell(S, "n", n_addr, "7"),
                    ],
                )],
                &[],
                &[],
            )
        };
        let ret_new = |len: usize, n: &str| {
            step(
                9,
                "return",
                &[(
                    "main",
                    M,
                    vec![
                        set_cell(M, "s", "0x1FFF0009E0", len, true),
                        cell(M, "n", "0x1FFF0009F0", n),
                    ],
                )],
                &[],
                &[],
            )
        };
        let old = [before.clone(), ret_old("0x1FFF000B50")];
        let new = [before.clone(), ret_new(2, "3")];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V2d]));
        // With the return value the old step lacked: still V2d.
        let mut with_ret = ret_new(2, "3").to_text();
        with_ret = with_ret.replace(
            r#""address":"0x1FFF0009F0","type":"int","displayValue":"3","rawValue":["C_DATA","0x1FFF0009F0","int","3"]}"#,
            &format!(
                r#""address":"0x1FFF0009F0","type":"int","displayValue":"3","rawValue":["C_DATA","0x1FFF0009F0","int","3"]}},{}"#,
                cell(M, "__return__", "<register>", "12")
            ),
        );
        let new_ret = [before.clone(), with_return(parse(&with_ret).unwrap(), 12)];
        assert_eq!(
            classify(&old, &new_ret, 1, 1, &[]),
            Some(vec![MemClass::V2d])
        );
        // The old frame id did not change: a difference.
        let same_id = [
            before.clone(),
            step(
                9,
                "return",
                &[(
                    "main",
                    M,
                    vec![
                        set_unknown(M, "s", "0x1FFF000B40"),
                        cell(M, "n", "0x1FFF000B50", "7"),
                    ],
                )],
                &[],
                &[],
            ),
        ];
        assert_eq!(classify(&same_id, &new, 1, 1, &[]), None);
        // A count other than the row before's: a difference.
        assert_eq!(
            classify(&old, &[before.clone(), ret_new(3, "3")], 1, 1, &[]),
            None
        );
        // A scalar that changed since the row before: a difference.
        assert_eq!(
            classify(&old, &[before.clone(), ret_new(2, "4")], 1, 1, &[]),
            None
        );
        // Cells shifted by different amounts: a difference.
        assert_eq!(
            classify(&[before.clone(), ret_old("0x1FFF000B58")], &new, 1, 1, &[]),
            None
        );
    }

    /// V3c: a range-for whose block lies within its own line: the engine's
    /// row there leads with the block's unset locals, which no row before
    /// or after shows on either side.
    #[test]
    fn v3c_block_confined_to_one_line() {
        let m = |line, cells: Vec<String>| step(line, "step_line", &[("main", M, cells)], &[], &[]);
        let a = || cell(M, "a", "0x1FFF000A98", "5");
        let x = |dv: &str| cell(M, "x", "0x1FFF000A60", dv);
        let old = [m(7, vec![a()]), m(8, vec![a()]), m(9, vec![a()])];
        let new = [
            m(7, vec![a()]),
            m(8, vec![x("<UNINITIALIZED>"), a()]),
            m(9, vec![a()]),
        ];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V3c]));
        // The next old row reaches the block: V3's evidence, not V3c.
        let reached = [m(7, vec![a()]), m(8, vec![a()]), m(9, vec![x("1"), a()])];
        assert_eq!(
            classify(&reached, &new, 1, 1, &[]),
            Some(vec![MemClass::V3])
        );
        // The engine's next row still shows it: a difference.
        let longer = [
            m(7, vec![a()]),
            m(8, vec![x("<UNINITIALIZED>"), a()]),
            m(9, vec![x("1"), a()]),
        ];
        assert_eq!(classify(&old, &longer, 1, 1, &[]), None);
        // Already set: a difference.
        let set = [m(7, vec![a()]), m(8, vec![x("1"), a()]), m(9, vec![a()])];
        assert_eq!(classify(&old, &set, 1, 1, &[]), None);
    }

    /// V3d: the old row shows the engine's previous row's variable set
    /// (stale PC), while the old row before is stale as well.
    #[test]
    fn v3d_chained_stale_pc() {
        let m = |line, cells: Vec<String>| step(line, "step_line", &[("main", M, cells)], &[], &[]);
        let w = || cell(M, "w", "0x1FFF0007B0", "2");
        let e = || cell(M, "e", "0x1FFF0007D0", "1");
        let c = || cell(M, "c", "0x1FFF0007C0", "0");
        let n = |dv: &str| cell(M, "N", "0x1FFF0007AC", dv);
        let old = [
            m(55, vec![w(), e(), c(), n("6")]),
            m(46, vec![e(), c(), n("6")]),
        ];
        let new = [m(55, vec![e(), c(), n("6")]), m(46, vec![n("6")])];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V3d]));
        // The engine's previous row has another set: a difference.
        let other = [m(55, vec![c(), n("6")]), m(46, vec![n("6")])];
        assert_eq!(classify(&old, &other, 1, 1, &[]), None);
        // A shared cell differs: a difference.
        let changed = [m(55, vec![e(), c(), n("6")]), m(46, vec![n("7")])];
        assert_eq!(classify(&old, &changed, 1, 1, &[]), None);
    }

    /// V8: `st` shares its (not yet constructed) slot with the block-scoped
    /// `edge`; the old printer found `edge` first at that address. The
    /// engine's `st` keeps its declared type, as on its row before the
    /// block (where it is not aliased).
    #[test]
    fn v8_same_slot_alias() {
        let row =
            |line, cells: Vec<String>| step(line, "step_line", &[("main", M, cells)], &[], &[]);
        let edge = |dv: &str| cell(M, "edge", "0x1FFF000858", dv);
        let st_raw = |ty: &str| {
            format!(
                r#"{{"id":"stack-{M}-st","name":"st","source":"stack","kind":"struct","address":"0x1FFF000858","type":"{ty}","displayValue":"{ty}","rawValue":["C_STRUCT","0x1FFF000858","{ty}"],"children":[]}}"#
            )
        };
        let before = row(23, vec![st_raw("stack<int>")]);
        let old = [
            before.clone(),
            row(25, vec![edge("3"), cell(M, "st", "0x1FFF000858", "3")]),
        ];
        let new = [
            before.clone(),
            row(25, vec![edge("3"), st_raw("stack<int>")]),
        ];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V8]));
        // The old cell is not a copy of the earlier one: a difference.
        let not_copy = [
            before.clone(),
            row(25, vec![edge("3"), cell(M, "st", "0x1FFF000858", "4")]),
        ];
        assert_eq!(classify(&not_copy, &new, 1, 1, &[]), None);
        // The earlier cell itself differs: a difference.
        let e4 = [
            before.clone(),
            row(25, vec![edge("4"), st_raw("stack<int>")]),
        ];
        assert_eq!(classify(&old, &e4, 1, 1, &[]), None);
        // The engine's `st` is not its declared type (as its unaliased row
        // shows): a difference.
        let wrong = [
            before.clone(),
            row(25, vec![edge("3"), st_raw("deque<int>")]),
        ];
        assert_eq!(classify(&old, &wrong, 1, 1, &[]), None);
        // The engine's `st` reads as the alias too: a difference.
        let as_alias = [
            before.clone(),
            row(25, vec![edge("3"), cell(M, "st", "0x1FFF000858", "5")]),
        ];
        assert_eq!(classify(&old, &as_alias, 1, 1, &[]), None);
        // No unaliased engine row to check against: a difference.
        let lone_old = [row(25, vec![edge("3"), cell(M, "st", "0x1FFF000858", "3")])];
        let lone_new = [row(25, vec![edge("3"), st_raw("stack<int>")])];
        assert_eq!(classify(&lone_old, &lone_new, 0, 0, &[]), None);
        // No earlier cell at that address: a difference.
        let apart = [
            before.clone(),
            row(
                25,
                vec![
                    cell(M, "edge", "0x1FFF000850", "3"),
                    cell(M, "st", "0x1FFF000858", "3"),
                ],
            ),
        ];
        let new_apart = [
            before,
            row(
                25,
                vec![cell(M, "edge", "0x1FFF000850", "3"), st_raw("stack<int>")],
            ),
        ];
        assert_eq!(classify(&apart, &new_apart, 1, 1, &[]), None);
    }

    /// V9: a stale iterator one past the end of `v`'s buffer claimed it
    /// first with its own element type in the old printer.
    #[test]
    fn v9_one_past_the_end_claim() {
        const F: &str = "f_0x1FFF000800_1";
        let it = |t: &str| {
            format!(
                r#"{{"id":"stack-{F}-it","name":"it","source":"stack","kind":"reference","address":"0x1FFF0007D8","type":"pointer","displayValue":"-> {t}","rawValue":["C_DATA","0x1FFF0007D8","pointer","{t}"],"targetAddress":"{t}","unresolved":true}}"#
            )
        };
        let row = |v: String, t: &str| {
            step(
                55,
                "step_line",
                &[("main", M, vec![v]), ("f", F, vec![it(t)])],
                &[],
                &[],
            )
        };
        // Old: three 8-byte elements from 0x4E53000; engine: the vector.
        let vec_cell = |n: usize, stride: u64| {
            let kids: Vec<String> = (0..n)
                .map(|i| {
                    let a = format!("0x{:X}", 0x4E53000 + i as u64 * stride);
                    format!(r#"{{"id":"stack-{M}-v-{i}","name":"[{i}]","source":"heap","kind":"scalar","address":"{a}","type":"int","displayValue":"{i}","rawValue":["C_DATA","{a}","int",{i}]}}"#)
                })
                .collect();
            format!(
                r#"{{"id":"stack-{M}-v","name":"v","source":"stack","kind":"container","address":"0x1FFF000930","type":"vector<int>","displayValue":"vector<int> · {n}","children":[{}],"length":{n},"containerKind":"vector","elementType":"int"}}"#,
                kids.join(",")
            )
        };
        let old = [
            row(vec_cell(2, 12), "0x4E53000"),
            row(vec_cell(3, 8), "0x4E53018"),
        ];
        let new = [
            row(vec_cell(2, 12), "0x4E53000"),
            row(vec_cell(2, 12), "0x4E53018"),
        ];
        assert_eq!(classify(&old, &new, 1, 1, &[]), Some(vec![MemClass::V9]));
        // No pointer at the block's end: a difference.
        let old2 = [
            row(vec_cell(2, 12), "0x4E53000"),
            row(vec_cell(3, 8), "0x4E53020"),
        ];
        let new2 = [
            row(vec_cell(2, 12), "0x4E53000"),
            row(vec_cell(2, 12), "0x4E53020"),
        ];
        assert_eq!(classify(&old2, &new2, 1, 1, &[]), None);
        // The engine's cell is not the row before's: a difference.
        let new3 = [
            row(vec_cell(2, 12), "0x4E53000"),
            row(vec_cell(1, 12), "0x4E53018"),
        ];
        assert_eq!(classify(&old, &new3, 1, 1, &[]), None);
    }
}
