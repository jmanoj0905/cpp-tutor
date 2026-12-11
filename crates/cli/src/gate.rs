//! `cpp-tutor gate`: the step-sequence and visual equivalence gates.
//!
//! For every case (a fixture under `frontend/tests/fixtures/**`, or an extra
//! `tracer/equivalence/<name>.cpp`), the gate records the code (cached by
//! [`crate::record`]), runs the engine, writes the result in the golden
//! format of `frontend/tests/exportVisual.test.ts`, and compares it with the
//! golden at `$HOME/.cache/cpp-tutor/goldens/<group>__<name>.json`:
//!
//! 1. **Steps.** Exact first. Otherwise the two sequences are aligned with an
//!    LCS over (line, event, function-name stack), and every row outside the
//!    alignment is put into one of the classes in [`StepClass`] by
//!    [`pre_classify`] and [`classify_gaps`], or left unclassified (`DIFF`;
//!    [`propose`] tags candidate classes awaiting approval). An aligned pair must
//!    agree on every other field (point `func_name`, stdout, `__return__`
//!    values, error, label).
//! 2. **Memory** (skipped by `--steps-only`). Each aligned pair's memory is
//!    compared by [`compare_memory`]: addresses (and the ids that embed them)
//!    are paired by first appearance, and a difference passes only as an
//!    `IMPROVEMENT` (see [`compare_memory`]).
//!
//! A compile-error case compares the error's line (and message).
//!
//! Rows print as `OK`, `STEP-CLASSIFIED(S1,S3)`, `IMPROVEMENT`, `DIFF` or
//! `FAIL`, the report goes to `$HOME/.cache/cpp-tutor/gate-report.md`, and
//! the exit status is 1 on any `DIFF` or `FAIL`.

use crate::jsonv::{self, Json};
use crate::record::{record, Lang};
use engine::dwarf::{DwarfModel, Type, TypeId};
use engine::frames::{frames_at, CallSites, UNKNOWN};
use engine::json::JsonWriter;
use engine::model::{decode_step, write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{build_steps, fingerprint, StepRow};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- steps --

/// One step as both sides are compared: a golden step, reduced.
#[derive(Debug, Clone, PartialEq)]
pub struct StepRec {
    pub line: i64,
    pub event: String,
    /// The point-level `func_name` ("" when absent).
    pub func_name: String,
    /// `stack_to_render` function names, outermost first.
    pub frames: Vec<String>,
    pub stdout: String,
    /// `(depth, value)` of each frame's `__return__`; the value is the
    /// `C_DATA` payload as JSON text.
    pub returns: Vec<(usize, String)>,
    pub error: Option<String>,
    pub label: Option<String>,
}

impl StepRec {
    pub fn from_golden(step: &Json) -> StepRec {
        let s = |k: &str| step.get(k).and_then(Json::as_str).map(str::to_string);
        let frames = step
            .get("frames")
            .and_then(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(|f| {
                f.get("func")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
        let returns = step
            .get("returns")
            .and_then(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(|r| {
                let depth = r.get("depth").and_then(Json::as_f64).unwrap_or(-1.0) as usize;
                let v = r.get("value").unwrap_or(&Json::Null);
                let v = match v.as_arr() {
                    Some(a) if a.len() >= 4 && a[0].as_str() == Some("C_DATA") => &a[3],
                    _ => v,
                };
                (depth, v.to_text())
            })
            .collect();
        StepRec {
            line: step.get("line").and_then(Json::as_f64).unwrap_or(0.0) as i64,
            event: s("event").unwrap_or_default(),
            func_name: s("func_name").unwrap_or_default(),
            frames,
            stdout: s("stdout").unwrap_or_default(),
            returns,
            error: s("error"),
            label: s("label"),
        }
    }

    /// `line event [f, g, ...]`, for reports.
    pub fn short(&self) -> String {
        format!("{} {} [{}]", self.line, self.event, self.frames.join(", "))
    }
}

/// Classes of accepted step-sequence differences (old pipeline vs engine;
/// see `pending-user-approval.md`). The old frame ids came from Valgrind's
/// stale guest registers, so these are artefacts of the old sequence that
/// the new log cannot (and should not) reproduce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StepClass {
    /// Duplicate caller frame and a missing `call` on a first call.
    S1,
    /// Extra `step_line` on a callee's first line after nested calls.
    S2,
    /// Extra caller step on a `}` line after returns.
    S3,
    /// Lines the old continuity filter lost; the engine shows them.
    S4,
    /// `main`'s prologue shown twice in the old sequence.
    S5,
    /// libc frame names: old `qsort_r` / `msort_with_tmp.part.0`, new `???`.
    S6,
}

impl StepClass {
    pub const ALL: [StepClass; 6] = [
        StepClass::S1,
        StepClass::S2,
        StepClass::S3,
        StepClass::S4,
        StepClass::S5,
        StepClass::S6,
    ];

    pub fn name(self) -> &'static str {
        match self {
            StepClass::S1 => "S1",
            StepClass::S2 => "S2",
            StepClass::S3 => "S3",
            StepClass::S4 => "S4",
            StepClass::S5 => "S5",
            StepClass::S6 => "S6",
        }
    }
}

/// Which sequence a reported row comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Old,
    New,
    /// An aligned pair that differs in a non-key field.
    Pair,
}

/// One row outside the exact alignment.
#[derive(Debug, Clone, PartialEq)]
pub struct RowNote {
    pub side: Side,
    /// Index in the old sequence (`Old`, `Pair`) or the new one (`New`).
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub class: Option<StepClass>,
    /// A candidate class not yet approved (see [`propose`]): reported, but
    /// the row still counts as unclassified (`DIFF`).
    pub proposed: Option<&'static str>,
    pub what: String,
}

#[derive(Debug, Clone, Default)]
pub struct StepCompare {
    /// Aligned (old, new) index pairs, in order.
    pub pairs: Vec<(usize, usize)>,
    /// Every unmatched or mismatched row.
    pub notes: Vec<RowNote>,
    /// Aligned pairs whose only difference is a `__return__` the old trace
    /// lacked and the engine has (a missing value made concrete).
    pub improvements: Vec<String>,
}

impl StepCompare {
    pub fn exact(&self) -> bool {
        self.notes.is_empty()
    }

    pub fn unclassified(&self) -> impl Iterator<Item = &RowNote> {
        self.notes.iter().filter(|n| n.class.is_none())
    }

    pub fn class_counts(&self) -> BTreeMap<StepClass, usize> {
        let mut m = BTreeMap::new();
        for n in &self.notes {
            if let Some(c) = n.class {
                *m.entry(c).or_insert(0) += 1;
            }
        }
        m
    }
}

/// Frame-name equality for the alignment: equal, or (S6) the engine has
/// `???` where the old trace named a function that is not user code (no
/// engine frame anywhere in the run carries that name).
fn name_eq(old: &str, new: &str, user: &HashSet<&str>) -> Option<bool> {
    if old == new {
        Some(false)
    } else if new == UNKNOWN && !user.contains(old) {
        Some(true)
    } else {
        None
    }
}

/// Key equality: `Some(relaxed)` when line, event and the name stack match
/// (`relaxed` when that needed the S6 rule).
fn key_eq(o: &StepRec, n: &StepRec, user: &HashSet<&str>) -> Option<bool> {
    if o.line != n.line || o.event != n.event || o.frames.len() != n.frames.len() {
        return None;
    }
    let mut relaxed = false;
    for (a, b) in o.frames.iter().zip(&n.frames) {
        relaxed |= name_eq(a, b, user)?;
    }
    Some(relaxed)
}

/// The non-key fields an aligned pair must share.
fn field_diffs(o: &StepRec, n: &StepRec, user: &HashSet<&str>) -> (Vec<String>, bool) {
    let mut d = Vec::new();
    let mut relaxed = false;
    match name_eq(&o.func_name, &n.func_name, user) {
        Some(r) => relaxed |= r,
        None => d.push(format!("func_name {:?} -> {:?}", o.func_name, n.func_name)),
    }
    if o.stdout != n.stdout {
        d.push(format!("stdout {:?} -> {:?}", o.stdout, n.stdout));
    }
    if o.returns != n.returns {
        d.push(format!("returns {:?} -> {:?}", o.returns, n.returns));
    }
    if o.error != n.error {
        d.push(format!("error {:?} -> {:?}", o.error, n.error));
    }
    if o.label != n.label {
        d.push(format!("label {:?} -> {:?}", o.label, n.label));
    }
    (d, relaxed)
}

/// Aligns `old` with `new` and notes every difference; see the module docs.
pub fn compare_steps(old: &[StepRec], new: &[StepRec]) -> StepCompare {
    let user: HashSet<&str> = new
        .iter()
        .flat_map(|r| r.frames.iter().map(String::as_str))
        .filter(|n| *n != UNKNOWN)
        .collect();
    let (m, n) = (old.len(), new.len());
    // LCS table, suffix form: t[i][j] = LCS of old[i..], new[j..].
    let w = n + 1;
    let mut t = vec![0u32; (m + 1) * w];
    let mut eq = vec![None::<bool>; m * n];
    let pre = pre_classify(old);
    for i in 0..m {
        if pre[i].is_some() {
            continue;
        }
        for j in 0..n {
            eq[i * n + j] = key_eq(&old[i], &new[j], &user);
        }
    }
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            t[i * w + j] = if eq[i * n + j].is_some() {
                t[(i + 1) * w + j + 1] + 1
            } else {
                t[(i + 1) * w + j].max(t[i * w + j + 1])
            };
        }
    }
    // Walk: prefer a match, then dropping an old row (so old-only rows come
    // before new-only rows within a gap).
    let mut out = StepCompare::default();
    let mut gap_old: Vec<usize> = Vec::new();
    let mut gap_new: Vec<usize> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut gaps: Vec<(Vec<usize>, Vec<usize>, Option<usize>)> = Vec::new();
    while i < m || j < n {
        if i < m && j < n && eq[i * n + j].is_some() && t[i * w + j] == t[(i + 1) * w + j + 1] + 1 {
            if !gap_old.is_empty() || !gap_new.is_empty() {
                gaps.push((
                    std::mem::take(&mut gap_old),
                    std::mem::take(&mut gap_new),
                    Some(out.pairs.len()),
                ));
            }
            out.pairs.push((i, j));
            i += 1;
            j += 1;
        } else if i < m && (j == n || t[(i + 1) * w + j] >= t[i * w + j + 1]) {
            gap_old.push(i);
            i += 1;
        } else {
            gap_new.push(j);
            j += 1;
        }
    }
    if !gap_old.is_empty() || !gap_new.is_empty() {
        gaps.push((gap_old, gap_new, None));
    }

    // Aligned pairs that differ outside the key.
    for &(a, b) in &out.pairs {
        let relaxed_key = eq[a * n + b] == Some(true);
        let (d, relaxed_fn) = field_diffs(&old[a], &new[b], &user);
        let return_filled = old[a].returns.is_empty()
            && !new[b].returns.is_empty()
            && d.len() == 1
            && d[0].starts_with("returns ");
        if return_filled {
            out.improvements
                .push(format!("old {a} new {b}: {} | {}", old[a].short(), d[0]));
        } else if !d.is_empty() {
            out.notes.push(RowNote {
                side: Side::Pair,
                old: Some(a),
                new: Some(b),
                class: None,
                proposed: None,
                what: format!("{} | {}", old[a].short(), d.join("; ")),
            });
        } else if relaxed_key || relaxed_fn {
            out.notes.push(RowNote {
                side: Side::Pair,
                old: Some(a),
                new: Some(b),
                class: Some(StepClass::S6),
                proposed: None,
                what: format!("{} ~ {}", old[a].short(), new[b].short()),
            });
        }
    }
    for (go, gn, _) in &gaps {
        out.notes.extend(classify_gaps(old, new, &pre, go, gn));
    }
    out.notes.sort_by_key(|r| (r.old.or(r.new), r.new));
    propose(old, new, &mut out.notes);
    out
}

/// Tags unclassified rows with a candidate class that the user has not
/// approved yet. These rows stay `DIFF`; the tag only groups the evidence
/// in the report.
///
/// - **P1** first-call shift: an old `step_line` with stack `S` on line `L`
///   followed by an old-only `call` with stack `S + [f]` on line `M`, where
///   the engine has a `call` with stack `S + [f]` on `L` and, right after
///   it, a `step_line` with that stack on `M` (Valgrind's stale stack showed
///   the callee's entry in the caller's frame, so the `call` landed one row
///   late). All four rows are tagged.
/// - **P2** an aligned `call` pair whose only difference is the point
///   `func_name`: the old one names the caller (the stack's second
///   innermost frame), the engine's the callee.
/// - **P3** an old-only `step_line` right before an old `exception` row on
///   the same line with the same stack (the old trace had one record per
///   instruction, so the faulting instruction was a second record on the
///   line; the engine's recorder has one step for the line).
pub fn propose(old: &[StepRec], new: &[StepRec], notes: &mut [RowNote]) {
    let old_only: HashSet<usize> = notes
        .iter()
        .filter(|n| n.side == Side::Old && n.class.is_none())
        .filter_map(|n| n.old)
        .collect();
    let new_only: HashSet<usize> = notes
        .iter()
        .filter(|n| n.side == Side::New && n.class.is_none())
        .filter_map(|n| n.new)
        .collect();
    let mut tags: HashMap<(Side, usize), &'static str> = HashMap::new();
    for &i in &old_only {
        let o = &old[i];
        if !is(o, "step_line") {
            continue;
        }
        // P3
        if old
            .get(i + 1)
            .is_some_and(|x| is(x, "exception") && x.line == o.line && x.frames == o.frames)
        {
            tags.insert((Side::Old, i), "P3");
            continue;
        }
        // P1
        let Some(c) = old
            .get(i + 1)
            .filter(|c| old_only.contains(&(i + 1)) && is(c, "call"))
        else {
            continue;
        };
        if c.frames.len() != o.frames.len() + 1 || c.frames[..o.frames.len()] != o.frames[..] {
            continue;
        }
        let nc = new_only
            .iter()
            .copied()
            .find(|&j| is(&new[j], "call") && new[j].line == o.line && new[j].frames == c.frames);
        let Some(nc) = nc else { continue };
        let ns = new_only.iter().copied().find(|&j| {
            j == nc + 1
                && is(&new[j], "step_line")
                && new[j].line == c.line
                && new[j].frames == c.frames
        });
        if let Some(ns) = ns {
            tags.insert((Side::Old, i), "P1");
            tags.insert((Side::Old, i + 1), "P1");
            tags.insert((Side::New, nc), "P1");
            tags.insert((Side::New, ns), "P1");
        }
    }
    for n in notes.iter_mut().filter(|n| n.class.is_none()) {
        n.proposed = match n.side {
            Side::Old => n.old.and_then(|i| tags.get(&(Side::Old, i)).copied()),
            Side::New => n.new.and_then(|j| tags.get(&(Side::New, j)).copied()),
            Side::Pair => {
                let (o, w) = (&old[n.old.unwrap()], &new[n.new.unwrap()]);
                let k = o.frames.len();
                let only_fn = o.stdout == w.stdout
                    && o.returns == w.returns
                    && o.error == w.error
                    && o.label == w.label;
                (is(o, "call")
                    && only_fn
                    && k >= 2
                    && o.func_name == o.frames[k - 2]
                    && w.func_name == w.frames[k - 1])
                    .then_some("P2")
            }
        };
    }
}

fn names(r: &StepRec) -> &[String] {
    &r.frames
}

fn is(r: &StepRec, event: &str) -> bool {
    r.event == event
}

/// S3's first row: an old `step_line` right after a `return` row `R`, on
/// R's line, one frame shallower, whose innermost name is still R's
/// innermost name (Valgrind's stale PC was still in the callee after `ret`).
fn s3_head(old: &[StepRec], i: usize) -> bool {
    if i == 0 {
        return false;
    }
    let (r, x) = (&old[i - 1], &old[i]);
    is(r, "return")
        && is(x, "step_line")
        && x.line == r.line
        && x.frames.len() + 1 == r.frames.len()
        && !x.frames.is_empty()
        && x.frames.last() == r.frames.last()
}

/// S3 without a head: old row `i` is a `step_line` right after a `return`
/// row `R`, on R's call-site line, with R's stack minus its innermost frame,
/// and the next row's innermost function is the same as its own: exactly
/// the caller step the engine's same-line-return rule deletes. The old rule
/// kept it because a stale point (deleted later) sat between it and `R`.
fn s3_call_site(old: &[StepRec], i: usize) -> Option<StepClass> {
    let (r, y) = (&old[i - 1], &old[i]);
    let parent = &r.frames[..r.frames.len() - 1];
    if parent.is_empty() || y.frames != parent {
        return None;
    }
    let call_line = old[..i - 1]
        .iter()
        .rev()
        .find(|x| x.frames.len() == parent.len())
        .map(|x| x.line)?;
    let next_same_fn = old
        .get(i + 1)
        .is_some_and(|nx| nx.frames.last() == y.frames.last());
    (y.line == call_line && next_same_fn).then_some(StepClass::S3)
}

/// `n` is the `call` an S1 row `x` stands in for: same line and depth, same
/// frames above the innermost.
fn s1_call_for(x: &StepRec, n: &StepRec) -> bool {
    is(n, "call")
        && n.line == x.line
        && n.frames.len() == x.frames.len()
        && n.frames[..n.frames.len() - 1] == x.frames[..x.frames.len() - 1]
}

/// Old rows that are artefacts by their own shape and neighbours in the
/// old sequence, classified before the alignment and kept out of it (so the
/// LCS cannot pair an artefact with the real row it duplicates):
///
/// - **S5** row 0, when rows 0 and 1 are both `step_line` on the same line
///   with stack `[main]` (`main`'s prologue under the transient frame id,
///   then the real one).
/// - **S2** a `step_line` equal in line and stack to the row before it,
///   which is a `call` (a second record on the callee's first line).
/// - **S3** a row `X` satisfying [`s3_head`] after a `return` row `R`, when
///   either the next row `Y` is a `step_line` on R's call-site line (the
///   line of the last row at the caller's depth before R's invocation),
///   with R's stack minus its innermost frame (the caller's step there, which
///   the old same-line-return rule kept because `X` sat between it and the
///   `return`; `Y` is S3 too), or X's stack is not R's minus its innermost
///   frame (a callee name at the caller's depth); or, with no head, a row
///   satisfying [`s3_call_site`].
pub fn pre_classify(old: &[StepRec]) -> Vec<Option<StepClass>> {
    let mut pre = vec![None; old.len()];
    if old.len() >= 2 {
        let (a, b) = (&old[0], &old[1]);
        if is(a, "step_line")
            && is(b, "step_line")
            && a.line == b.line
            && a.frames == ["main"]
            && b.frames == a.frames
        {
            pre[0] = Some(StepClass::S5);
        }
    }
    for i in 1..old.len() {
        let (p, o) = (&old[i - 1], &old[i]);
        if is(o, "step_line") && is(p, "call") && p.line == o.line && p.frames == o.frames {
            pre[i] = Some(StepClass::S2);
        } else if pre[i].is_none() && is(p, "return") && is(o, "step_line") && !p.frames.is_empty()
        {
            if let Some(c) = s3_call_site(old, i) {
                pre[i] = Some(c);
            }
        }
        if pre[i].is_none() && s3_head(old, i) {
            let parent = &p.frames[..p.frames.len() - 1];
            // The call-site line: the caller's last row before this
            // invocation (every row in between is deeper).
            let call_line = old[..i - 1]
                .iter()
                .rev()
                .find(|r| r.frames.len() == parent.len())
                .map(|r| r.line);
            let y = old.get(i + 1).filter(|y| {
                is(y, "step_line")
                    && y.line != o.line
                    && Some(y.line) == call_line
                    && y.frames == parent
            });
            if y.is_some() {
                pre[i] = Some(StepClass::S3);
                pre[i + 1] = Some(StepClass::S3);
            } else if o.frames != parent {
                pre[i] = Some(StepClass::S3);
            }
        }
    }
    pre
}

/// Classifies the rows of one gap: old-only rows `go` and new-only rows
/// `gn` that lie between the same two aligned pairs. `pre` is
/// [`pre_classify`] of `old`: those rows keep their class.
///
/// The rules for the other rows (a row no rule covers stays unclassified,
/// i.e. `DIFF`):
///
/// Old-only row `o`:
/// - **S1** `o` is a `step_line` whose two innermost frame names are equal
///   (a duplicated caller frame, `[main, main]`, where the callee should
///   be), and the gap's new-only rows include the `call` it stands in for
///   (same line and depth, same frames above the innermost).
/// - **S3** `o` satisfies [`s3_head`] (left to the alignment by
///   [`pre_classify`] because its stack is also a real one, and unmatched).
///
/// New-only row `n[j]` (`n` = the full new sequence):
/// - **S1** in a gap with an S1 old row `X`: `n[j]` is the `call` `X`
///   stands in for, or a `step_line` whose stack is `X`'s minus its
///   innermost frame and whose next row is that `call` (the caller's step
///   on the call-site line).
/// - **S4** in a gap with no unclassified old-only row, `n[j]` is a
///   `step_line` that either (a) is on a different line from `n[j - 1]`
///   with the same stack as both `n[j - 1]` and `n[j + 1]` (no call or
///   return around it), or (b) is followed by a `return` on the same line
///   with the same stack (the step on the line a function returns from):
///   a line the old continuity filter dropped.
///
/// S6 is not a gap class: it is an aligned pair that matched only because
/// the engine names a libc frame `???` (see [`compare_steps`]).
pub fn classify_gaps(
    old: &[StepRec],
    new: &[StepRec],
    pre: &[Option<StepClass>],
    go: &[usize],
    gn: &[usize],
) -> Vec<RowNote> {
    let mut out = Vec::new();
    let mut s1: Vec<usize> = Vec::new();
    let mut old_unclassified = 0;
    for &i in go {
        let o = &old[i];
        let class = if pre[i].is_some() {
            pre[i]
        } else if is(o, "step_line")
            && o.frames.len() >= 2
            && o.frames[o.frames.len() - 1] == o.frames[o.frames.len() - 2]
            && gn.iter().any(|&j| s1_call_for(o, &new[j]))
        {
            s1.push(i);
            Some(StepClass::S1)
        } else if s3_head(old, i) {
            Some(StepClass::S3)
        } else {
            old_unclassified += 1;
            None
        };
        out.push(RowNote {
            side: Side::Old,
            old: Some(i),
            new: None,
            class,
            proposed: None,
            what: format!("old-only {}", o.short()),
        });
    }
    let s1_call = |n: &StepRec| s1.iter().any(|&x| s1_call_for(&old[x], n));
    for &j in gn {
        let n = &new[j];
        let class = if s1_call(n)
            || (is(n, "step_line")
                && new
                    .get(j + 1)
                    .is_some_and(|nx| s1_call(nx) && gn.contains(&(j + 1)))
                && s1
                    .iter()
                    .any(|&x| names(n) == &old[x].frames[..old[x].frames.len() - 1]))
        {
            Some(StepClass::S1)
        } else if old_unclassified == 0
            && is(n, "step_line")
            && ((j > 0
                && n.line != new[j - 1].line
                && names(n) == names(&new[j - 1])
                && new.get(j + 1).is_some_and(|nx| names(nx) == names(n)))
                || new.get(j + 1).is_some_and(|nx| {
                    is(nx, "return") && nx.line == n.line && nx.frames == n.frames
                }))
        {
            Some(StepClass::S4)
        } else {
            None
        };
        out.push(RowNote {
            side: Side::New,
            old: None,
            new: Some(j),
            class,
            proposed: None,
            what: format!("new-only {}", n.short()),
        });
    }
    out
}

// --------------------------------------------------------------- memory --

/// The outcome of comparing one step's memory.
#[derive(Debug, Clone, PartialEq)]
pub enum MemVerdict {
    Same,
    /// Every difference fills a placeholder; the paths.
    Improvement(Vec<String>),
    /// At least one other difference; the paths of all of them.
    Diff(Vec<String>),
}

/// Pairs old addresses with new ones by first appearance.
#[derive(Default)]
struct AddrPairing {
    o2n: HashMap<String, String>,
    n2o: HashMap<String, String>,
}

impl AddrPairing {
    fn pair(&mut self, o: &str, n: &str) -> bool {
        match (self.o2n.get(o), self.n2o.get(n)) {
            (Some(x), Some(y)) => x == n && y == o,
            (None, None) => {
                self.o2n.insert(o.to_string(), n.to_string());
                self.n2o.insert(n.to_string(), o.to_string());
                true
            }
            _ => false,
        }
    }
}

/// Splits `s` into literal text and `0x…` address tokens (`0x0` is
/// literal: a null pointer is not an address to pair).
fn addr_tokens(s: &str) -> Vec<(bool, &str)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let (mut i, mut lit) = (0, 0);
    while i + 2 < b.len() + 1 {
        if i + 2 < b.len()
            && b[i] == b'0'
            && (b[i + 1] == b'x' || b[i + 1] == b'X')
            && b[i + 2].is_ascii_hexdigit()
        {
            let mut e = i + 2;
            while e < b.len() && b[e].is_ascii_hexdigit() {
                e += 1;
            }
            let tok = &s[i..e];
            if tok
                .trim_start_matches("0x")
                .trim_start_matches("0X")
                .bytes()
                .all(|c| c == b'0')
            {
                i = e;
                continue;
            }
            if lit < i {
                out.push((false, &s[lit..i]));
            }
            out.push((true, tok));
            i = e;
            lit = e;
        } else {
            i += 1;
        }
    }
    if lit < s.len() {
        out.push((false, &s[lit..]));
    }
    out
}

fn str_eq(o: &str, n: &str, p: &mut AddrPairing) -> bool {
    if o == n && !o.contains("0x") && !o.contains("0X") {
        return true;
    }
    let (a, b) = (addr_tokens(o), addr_tokens(n));
    a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| match (x, y) {
            ((false, s), (false, t)) => s == t,
            ((true, s), (true, t)) => p.pair(s, t),
            _ => false,
        })
}

/// An old value that only stands in for one the old pipeline could not
/// recover: `null` or the `"?"` placeholder.
fn is_placeholder(v: &Json) -> bool {
    matches!(v, Json::Null) || v.as_str() == Some("?")
}

fn walk(
    o: &Json,
    n: &Json,
    path: &mut String,
    in_ph: bool,
    p: &mut AddrPairing,
    imp: &mut Vec<String>,
    diff: &mut Vec<String>,
) {
    let same = match (o, n) {
        (Json::Str(a), Json::Str(b)) => str_eq(a, b, p),
        (Json::Num(a), Json::Num(b)) => a == b,
        (Json::Bool(a), Json::Bool(b)) => a == b,
        (Json::Null, Json::Null) => true,
        (Json::Arr(a), Json::Arr(b)) => {
            let len = path.len();
            for k in 0..a.len().max(b.len()) {
                let _ = write!(path, "[{k}]");
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => walk(x, y, path, in_ph, p, imp, diff),
                    (None, Some(_)) if in_ph => imp.push(path.clone()),
                    _ => diff.push(path.clone()),
                }
                path.truncate(len);
            }
            return;
        }
        (Json::Obj(a), Json::Obj(b)) => {
            // A cell whose old children were placeholders: its whole subtree
            // may change to concrete values.
            let ph = in_ph || o.get("placeholders") == Some(&Json::Bool(true));
            let mut keys: Vec<&str> = a.iter().chain(b).map(|(k, _)| k.as_str()).collect();
            keys.sort_unstable();
            keys.dedup();
            let len = path.len();
            for k in keys {
                let _ = write!(path, ".{k}");
                match (o.get(k), n.get(k)) {
                    (Some(x), Some(y)) => walk(x, y, path, ph, p, imp, diff),
                    (None, Some(_)) => imp.push(path.clone()),
                    (Some(_), None) if ph => imp.push(path.clone()),
                    _ => diff.push(path.clone()),
                }
                path.truncate(len);
            }
            return;
        }
        _ => false,
    };
    if !same {
        if in_ph || is_placeholder(o) {
            imp.push(path.clone());
        } else {
            diff.push(path.clone());
        }
    }
}

/// Compares one step's memory (`normalizeMemory` JSON) old vs new.
///
/// Addresses (`0x…` tokens anywhere in a string, ids included) are paired
/// by first appearance in a key-sorted walk, so a uniform shift compares
/// equal. A difference is an improvement when the old value is missing (a
/// key only the new side has), `null`, or `"?"`, or lies inside a cell whose
/// old `placeholders` is `true`; any other difference makes the step a
/// `Diff`.
pub fn compare_memory(old: &Json, new: &Json) -> MemVerdict {
    let mut p = AddrPairing::default();
    let (mut imp, mut diff) = (Vec::new(), Vec::new());
    walk(
        old,
        new,
        &mut String::new(),
        false,
        &mut p,
        &mut imp,
        &mut diff,
    );
    if !diff.is_empty() {
        diff.extend(imp);
        MemVerdict::Diff(diff)
    } else if !imp.is_empty() {
        MemVerdict::Improvement(imp)
    } else {
        MemVerdict::Same
    }
}

// ----------------------------------------------------------- comparison --

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Ok,
    Classified,
    Improvement,
    Diff,
    Fail,
}

/// The comparison of one case.
#[derive(Debug, Clone)]
pub struct CaseResult {
    pub verdict: Verdict,
    pub steps: StepCompare,
    pub old_len: usize,
    pub new_len: usize,
    /// (old index, paths) of memory improvements.
    pub improvements: Vec<(usize, Vec<String>)>,
    /// (old index, paths) of memory differences.
    pub mem_diffs: Vec<(usize, Vec<String>)>,
    pub note: String,
}

impl CaseResult {
    pub fn fail(note: String) -> CaseResult {
        CaseResult {
            verdict: Verdict::Fail,
            steps: StepCompare::default(),
            old_len: 0,
            new_len: 0,
            improvements: Vec::new(),
            mem_diffs: Vec::new(),
            note,
        }
    }

    /// `OK`, `STEP-CLASSIFIED(S1,S3)`, `IMPROVEMENT`, `DIFF` or `FAIL`.
    pub fn label(&self) -> String {
        match self.verdict {
            Verdict::Ok => "OK".into(),
            Verdict::Fail => "FAIL".into(),
            Verdict::Diff => "DIFF".into(),
            Verdict::Classified | Verdict::Improvement => {
                let classes: Vec<&str> =
                    self.steps.class_counts().keys().map(|c| c.name()).collect();
                let mut s = String::new();
                if !classes.is_empty() {
                    s = format!("STEP-CLASSIFIED({})", classes.join(","));
                }
                if !self.improvements.is_empty() || !self.steps.improvements.is_empty() {
                    if !s.is_empty() {
                        s.push('+');
                    }
                    s.push_str("IMPROVEMENT");
                }
                s
            }
        }
    }
}

fn steps_of(golden: &Json) -> &[Json] {
    golden.get("steps").and_then(Json::as_arr).unwrap_or(&[])
}

/// Compares two goldens (old = today's pipeline, new = the engine).
pub fn compare_goldens(old: &Json, new: &Json, steps_only: bool) -> CaseResult {
    let (os, ns) = (steps_of(old), steps_of(new));
    let orecs: Vec<StepRec> = os.iter().map(StepRec::from_golden).collect();
    let nrecs: Vec<StepRec> = ns.iter().map(StepRec::from_golden).collect();
    let steps = compare_steps(&orecs, &nrecs);
    let mut r = CaseResult {
        verdict: Verdict::Ok,
        old_len: orecs.len(),
        new_len: nrecs.len(),
        improvements: Vec::new(),
        mem_diffs: Vec::new(),
        note: String::new(),
        steps,
    };
    if !steps_only {
        for &(a, b) in &r.steps.pairs {
            let (Some(om), Some(nm)) = (os[a].get("memory"), ns[b].get("memory")) else {
                continue;
            };
            match compare_memory(om, nm) {
                MemVerdict::Same => {}
                MemVerdict::Improvement(p) => r.improvements.push((a, p)),
                MemVerdict::Diff(p) => r.mem_diffs.push((a, p)),
            }
        }
    }
    r.verdict = if r.steps.unclassified().next().is_some() || !r.mem_diffs.is_empty() {
        Verdict::Diff
    } else if !r.improvements.is_empty() || !r.steps.improvements.is_empty() {
        Verdict::Improvement
    } else if !r.steps.exact() {
        Verdict::Classified
    } else {
        Verdict::Ok
    };
    r
}

// --------------------------------------------------------------- engine --

/// The engine's run of one recording, in the golden format.
pub struct EngineRun {
    pub golden: String,
    /// Rows with a `???` frame that is not the innermost.
    pub interior_unknown: usize,
    /// `build_steps` wall time.
    pub steps_time: Duration,
}

/// Byte size of `t` for the temporary fingerprint (capped).
fn type_size(m: &DwarfModel, t: TypeId) -> u64 {
    let mut t = t;
    for _ in 0..64 {
        match m.ty(t) {
            Type::Base { size, .. } | Type::Pointer { size, .. } => return *size,
            Type::Struct { size, .. } | Type::Enum { size, .. } => return *size,
            Type::Reference { .. } => return 8,
            Type::Array { elem, dims } => {
                let n: u64 = dims.iter().product();
                return n.saturating_mul(type_size(m, *elem));
            }
            Type::Typedef { target, .. } | Type::Qual { target } => t = *target,
            Type::Void => return 0,
        }
    }
    0
}

const FP_CAP: u64 = 1 << 16;

/// Writes the engine's steps for `exe` + `log` in the golden format.
pub fn run_engine(exe: &[u8], log: &[u8], source: &str) -> Result<EngineRun, String> {
    let prog = Program::load(exe, log).map_err(|e| e.to_string())?;
    let trace = prog.trace(log).map_err(|e| e.to_string())?;
    let (model, syms) = (&prog.model, &prog.syms);
    let sites = CallSites::build(&trace, syms);

    // Temporary fingerprint (Task 8 replaces it): the replayed bytes of every
    // frame variable, each frame read at its `frame_source` step (a fixed
    // call row's callee from the next raw step, so no return value).
    let mut buf = Vec::new();
    let fp = |row: &StepRow| -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |b: u8| {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let mut k = 0;
        while k < row.frame_source.len() {
            // Frames that share a source step share one seek.
            let src = row.frame_source[k] as usize;
            let mem = trace.seek(src);
            let frames = frames_at(&trace, model, syms, &sites, src, &mem);
            while k < row.frame_source.len() && row.frame_source[k] as usize == src {
                if let Some(f) = frames.get(k) {
                    for v in &f.vars {
                        let Some(addr) = v.addr else { continue };
                        let size = type_size(model, v.var.ty).min(FP_CAP) as usize;
                        buf.resize(size, 0);
                        mem.read(addr, &mut buf);
                        for &b in &buf {
                            mix(b);
                        }
                    }
                }
                k += 1;
            }
        }
        fingerprint(row, h)
    };

    let t0 = Instant::now();
    let seq = build_steps(
        &trace,
        |i| frames_at(&trace, model, syms, &sites, i, &trace.seek(i)),
        fp,
        source,
    );
    let steps_time = t0.elapsed();

    let mut w = JsonWriter::new();
    let mut arena = CellArena::default();
    let mut interior_unknown = 0;
    w.begin_object();
    w.key("steps");
    w.begin_array();
    for (i, row) in seq.rows.iter().enumerate() {
        let event = seq.event_name(i);
        // C2: the point's func_name is the top of the raw step's own frames
        // (the caller's at a fixed `call` row).
        let func = if row.event == engine::steps::Event::Call {
            let raw = row.raw as usize;
            frames_at(&trace, model, syms, &sites, raw, &trace.seek(raw))
                .last()
                .map(|f| f.name)
                .unwrap_or("")
        } else {
            row.frames.last().map(|f| f.name).unwrap_or("")
        };
        let n = row.frames.len();
        if row
            .frames
            .iter()
            .take(n.saturating_sub(1))
            .any(|f| f.name == UNKNOWN)
        {
            interior_unknown += 1;
        }
        w.begin_object();
        w.key("line");
        w.i64(row.line as i64);
        w.key("event");
        w.string(event);
        w.key("func_name");
        w.string(func);
        w.key("frames");
        w.begin_array();
        for f in &row.frames {
            w.begin_object();
            w.key("func");
            w.string(f.name);
            w.key("frame_id");
            w.string_fmt(format_args!("{}", f.frame_id));
            w.end_object();
        }
        w.end_array();
        w.key("stdout");
        let out = trace.stdout_at(row.raw as usize);
        let out = &out[..(row.stdout_len as usize).min(out.len())];
        w.string(&String::from_utf8_lossy(out));
        w.key("returns");
        w.begin_array();
        if let Some(v) = row.ret_value {
            w.begin_object();
            w.key("depth");
            w.u64(n.saturating_sub(1) as u64);
            w.key("value");
            w.i64(v as i64);
            w.end_object();
        }
        w.end_array();
        w.key("error");
        match seq.exception_msg(i) {
            Some(e) => w.string(&e),
            None => w.null(),
        }
        w.key("label");
        match seq.label {
            Some(l) if i + 1 == seq.rows.len() => w.string(l.event_name()),
            _ => w.null(),
        }
        w.key("memory");
        let mem = decode_step(&trace, model, &seq, i, &mut arena);
        write_memory_json(&mem, &mut w);
        arena = mem.into_arena();
        w.end_object();
    }
    w.end_array();
    w.end_object();
    Ok(EngineRun {
        golden: w.into_string(),
        interior_unknown,
        steps_time,
    })
}

/// A compile error in the golden format: one `uncaught_exception` step.
fn compile_error_golden(line: Option<u32>, message: &str) -> String {
    let mut w = JsonWriter::new();
    w.begin_object();
    w.key("steps");
    w.begin_array();
    w.begin_object();
    w.key("line");
    match line {
        Some(l) => w.u64(l as u64),
        None => w.null(),
    }
    w.key("event");
    w.string("uncaught_exception");
    w.key("func_name");
    w.null();
    w.key("frames");
    w.begin_array();
    w.end_array();
    w.key("stdout");
    w.string("");
    w.key("returns");
    w.begin_array();
    w.end_array();
    w.key("error");
    w.string(message);
    w.key("label");
    w.null();
    w.end_object();
    w.end_array();
    w.end_object();
    w.into_string()
}

// ----------------------------------------------------------------- cases --

/// One gate input.
#[derive(Debug, Clone)]
pub struct Case {
    /// `dp`, `root`, `extras`, ...
    pub group: String,
    pub name: String,
    pub source: String,
    pub stdin: String,
    /// A fixture with no trace: `{status: compile_error, line, message}`.
    pub compile_error: Option<(Option<u32>, String)>,
}

impl Case {
    pub fn key(&self) -> String {
        format!("{}__{}", self.group, self.name)
    }
}

fn json_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            json_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push(p);
        }
    }
}

/// Every fixture (with `code` or a sibling `.cpp`) and every extra.
pub fn discover(repo: &Path) -> Result<Vec<Case>, String> {
    let fixtures = repo.join("frontend/tests/fixtures");
    let mut files = Vec::new();
    json_files(&fixtures, &mut files);
    let mut cases = Vec::new();
    for p in files {
        let rel = p.strip_prefix(&fixtures).unwrap_or(&p);
        let mut parts: Vec<String> = rel
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let name = parts.pop().unwrap_or_default();
        let group = if parts.is_empty() {
            "root".to_string()
        } else {
            parts.join("_")
        };
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let j = jsonv::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        let source = match j.get("code").and_then(Json::as_str) {
            Some(c) => c.to_string(),
            None => match std::fs::read_to_string(p.with_extension("cpp")) {
                Ok(s) => s,
                Err(_) => continue,
            },
        };
        let compile_error = if j.get("status").and_then(Json::as_str) == Some("compile_error") {
            let line = j.get("line").and_then(Json::as_f64).map(|l| l as u32);
            let msg = j
                .get("message")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            Some((line, msg))
        } else {
            None
        };
        cases.push(Case {
            group,
            name,
            source,
            stdin: String::new(),
            compile_error,
        });
    }
    let extras = repo.join("tracer/equivalence");
    let mut srcs: Vec<PathBuf> = std::fs::read_dir(&extras)
        .map_err(|e| format!("{}: {e}", extras.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("cpp"))
        .collect();
    srcs.sort();
    for p in srcs {
        let source = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let name = p
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        cases.push(Case {
            group: "extras".into(),
            name,
            source,
            stdin: String::new(),
            compile_error: None,
        });
    }
    Ok(cases)
}

pub struct Options {
    pub group: Option<String>,
    pub only: Vec<String>,
    pub steps_only: bool,
    /// Also write each engine golden to `<cache>/engine/<key>.json`.
    pub dump: bool,
    pub jobs: usize,
}

pub fn cache_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join(".cache/cpp-tutor"))
}

/// The result of one case plus per-run facts for the report.
pub struct Outcome {
    pub case: Case,
    pub result: CaseResult,
    pub interior_unknown: Option<usize>,
    pub steps_time: Option<Duration>,
}

fn run_case(case: &Case, cache: &Path, opts: &Options) -> Outcome {
    let mut out = Outcome {
        case: case.clone(),
        result: CaseResult::fail(String::new()),
        interior_unknown: None,
        steps_time: None,
    };
    let rec = match record(&case.source, Lang::Cpp, &case.stdin) {
        Ok(r) => r,
        Err(e) => {
            out.result = CaseResult::fail(format!("record: {e}"));
            return out;
        }
    };
    let engine_golden = if let Some(ce) = &rec.compile_error {
        compile_error_golden(ce.line, &ce.message)
    } else {
        let exe = match std::fs::read(&rec.exe) {
            Ok(b) => b,
            Err(e) => {
                out.result = CaseResult::fail(format!("{}: {e}", rec.exe.display()));
                return out;
            }
        };
        let log = match std::fs::read(&rec.log) {
            Ok(b) => b,
            Err(e) => {
                out.result = CaseResult::fail(format!("{}: {e}", rec.log.display()));
                return out;
            }
        };
        match run_engine(&exe, &log, &case.source) {
            Ok(r) => {
                out.interior_unknown = Some(r.interior_unknown);
                out.steps_time = Some(r.steps_time);
                r.golden
            }
            Err(e) => {
                out.result = CaseResult::fail(format!("engine: {e}"));
                return out;
            }
        }
    };
    if opts.dump {
        let d = cache.join("engine");
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(format!("{}.json", case.key())), &engine_golden);
    }
    let new = match jsonv::parse(&engine_golden) {
        Ok(j) => j,
        Err(e) => {
            out.result = CaseResult::fail(format!("engine json: {e}"));
            return out;
        }
    };
    let old = if let Some((line, msg)) = &case.compile_error {
        jsonv::parse(&compile_error_golden(*line, msg)).expect("own json")
    } else {
        let p = cache.join("goldens").join(format!("{}.json", case.key()));
        match std::fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|t| jsonv::parse(&t))
        {
            Ok(j) => j,
            Err(e) => {
                out.result = CaseResult::fail(format!("golden {}: {e}", p.display()));
                return out;
            }
        }
    };
    out.result = compare_goldens(&old, &new, opts.steps_only);
    out
}

/// Runs the gate; returns whether it passed (no DIFF, no FAIL).
pub fn run(repo: &Path, opts: &Options) -> Result<bool, String> {
    let cache = cache_dir()?;
    let cases: Vec<Case> = discover(repo)?
        .into_iter()
        .filter(|c| opts.group.as_deref().is_none_or(|g| g == c.group))
        .filter(|c| opts.only.is_empty() || opts.only.iter().any(|o| *o == c.name || *o == c.key()))
        .collect();
    if cases.is_empty() {
        return Err("no cases match".into());
    }
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Outcome>>> = Mutex::new((0..cases.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..opts.jobs.max(1) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(c) = cases.get(i) else { break };
                let o = run_case(c, &cache, opts);
                eprintln!("{:<24} {}", o.result.label(), c.key());
                results.lock().unwrap()[i] = Some(o);
            });
        }
    });
    let outcomes: Vec<Outcome> = results
        .into_inner()
        .unwrap()
        .into_iter()
        .flatten()
        .collect();
    let report = report(&outcomes, opts);
    let path = cache.join("gate-report.md");
    std::fs::write(&path, &report).map_err(|e| format!("{}: {e}", path.display()))?;
    for o in &outcomes {
        let r = &o.result;
        let mut line = format!("{:<28} {}", r.label(), o.case.key());
        if r.verdict != Verdict::Fail {
            let _ = write!(line, "  (old {}, new {})", r.old_len, r.new_len);
        }
        if !r.note.is_empty() {
            let _ = write!(line, "  {}", r.note);
        }
        println!("{line}");
        if r.verdict == Verdict::Diff {
            for n in r.steps.unclassified().take(5) {
                println!("    {}", n.what);
            }
            for (i, p) in r.mem_diffs.iter().take(3) {
                println!(
                    "    memory step {i}: {}",
                    p.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                );
            }
        }
    }
    let s = summary(&outcomes);
    println!("{s}");
    println!("report: {}", path.display());
    Ok(outcomes.iter().all(|o| o.result.verdict < Verdict::Diff))
}

fn totals(outcomes: &[Outcome]) -> (BTreeMap<Verdict, usize>, BTreeMap<StepClass, usize>, usize) {
    let mut v = BTreeMap::new();
    let mut c = BTreeMap::new();
    let mut unclassified = 0;
    for o in outcomes {
        *v.entry(o.result.verdict).or_insert(0) += 1;
        for (k, n) in o.result.steps.class_counts() {
            *c.entry(k).or_insert(0) += n;
        }
        unclassified += o.result.steps.unclassified().count();
    }
    (v, c, unclassified)
}

fn summary(outcomes: &[Outcome]) -> String {
    let (v, c, un) = totals(outcomes);
    let g = |k| v.get(&k).copied().unwrap_or(0);
    let classes: Vec<String> = c.iter().map(|(k, n)| format!("{}={n}", k.name())).collect();
    format!(
        "gate: {} cases: {} OK, {} STEP-CLASSIFIED, {} IMPROVEMENT, {} DIFF, {} FAIL; classified rows [{}]; unclassified rows {}",
        outcomes.len(),
        g(Verdict::Ok),
        g(Verdict::Classified),
        g(Verdict::Improvement),
        g(Verdict::Diff),
        g(Verdict::Fail),
        classes.join(" "),
        un
    )
}

fn report(outcomes: &[Outcome], opts: &Options) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# cpp-tutor gate report\n");
    let _ = writeln!(
        s,
        "Mode: {}\n",
        if opts.steps_only {
            "steps only"
        } else {
            "steps + memory"
        }
    );
    let _ = writeln!(s, "{}\n", summary(outcomes));
    let _ = writeln!(s, "## Per case\n");
    let _ = writeln!(s, "| case | verdict | old | new | S1 | S2 | S3 | S4 | S5 | S6 | unclassified | interior `???` rows | steps ms |");
    let _ = writeln!(s, "|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for o in outcomes {
        let r = &o.result;
        let cc = r.steps.class_counts();
        let cells: Vec<String> = StepClass::ALL
            .iter()
            .map(|k| cc.get(k).copied().unwrap_or(0).to_string())
            .collect();
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            o.case.key(),
            r.label(),
            r.old_len,
            r.new_len,
            cells.join(" | "),
            r.steps.unclassified().count(),
            o.interior_unknown
                .map(|n| n.to_string())
                .unwrap_or("-".into()),
            o.steps_time
                .map(|d| format!("{:.1}", d.as_secs_f64() * 1e3))
                .unwrap_or("-".into()),
        );
    }
    let _ = writeln!(s, "\n## Examples per class\n");
    for k in StepClass::ALL {
        let _ = writeln!(s, "### {}\n", k.name());
        let mut shown = 0;
        for o in outcomes {
            for n in o.result.steps.notes.iter().filter(|n| n.class == Some(k)) {
                if shown >= 6 {
                    break;
                }
                let _ = writeln!(
                    s,
                    "- `{}` old {:?} new {:?}: {}",
                    o.case.key(),
                    n.old,
                    n.new,
                    n.what
                );
                shown += 1;
            }
        }
        if shown == 0 {
            let _ = writeln!(s, "(none)");
        }
        let _ = writeln!(s);
    }
    let _ = writeln!(s, "## DIFF and FAIL\n");
    for o in outcomes
        .iter()
        .filter(|o| o.result.verdict >= Verdict::Diff)
    {
        let r = &o.result;
        let _ = writeln!(s, "### {} ({})\n", o.case.key(), r.label());
        if !r.note.is_empty() {
            let _ = writeln!(s, "{}\n", r.note);
        }
        for n in r.steps.unclassified() {
            let tag = n.proposed.map(|p| format!(" [{p}]")).unwrap_or_default();
            let _ = writeln!(s, "- old {:?} new {:?}{tag}: {}", n.old, n.new, n.what);
        }
        for (i, p) in r.mem_diffs.iter().take(10) {
            let _ = writeln!(
                s,
                "- memory step {i}: {}",
                p.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
            );
        }
        let _ = writeln!(s);
    }
    let _ = writeln!(s, "## Proposed classes (not approved: still DIFF)\n");
    for tag in ["P1", "P2", "P3"] {
        let rows: Vec<String> = outcomes
            .iter()
            .flat_map(|o| {
                o.result
                    .steps
                    .notes
                    .iter()
                    .filter(|n| n.proposed == Some(tag))
                    .map(move |n| {
                        format!(
                            "- `{}` old {:?} new {:?}: {}",
                            o.case.key(),
                            n.old,
                            n.new,
                            n.what
                        )
                    })
            })
            .collect();
        let _ = writeln!(s, "### {tag} ({} rows)\n", rows.len());
        for r in rows.iter().take(8) {
            let _ = writeln!(s, "{r}");
        }
        let _ = writeln!(s);
    }
    let _ = writeln!(
        s,
        "## Step improvements (a `__return__` the old trace lacked)\n"
    );
    for o in outcomes {
        for i in &o.result.steps.improvements {
            let _ = writeln!(s, "- `{}` {i}", o.case.key());
        }
    }
    let _ = writeln!(s, "\n## Memory improvements\n");
    for o in outcomes {
        for (i, p) in &o.result.improvements {
            let _ = writeln!(
                s,
                "- `{}` step {i}: {}",
                o.case.key(),
                p.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
            );
        }
    }
    s
}
