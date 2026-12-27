//! `cpp-tutor gate`: the step-sequence and visual equivalence gates.
//!
//! For every case (a fixture under `tests/fixtures/**`, or an extra
//! `tests/equivalence/<name>.cpp`), the gate records the code (cached by
//! [`crate::record`]), runs the engine, writes the result in the golden
//! format of `tests/reference/exportVisual.test.ts`, and compares it with the
//! golden at `$HOME/.cache/cpp-tutor/goldens/<group>__<name>.json`.
//!
//! Run `scripts/compare-web.sh` to export independent references from
//! the archived web release, then compare the current Rust implementation.
//! Set `CPP_TUTOR_GATE_DIR` to isolate reference inputs and reports from
//! the normal cache. The recorder cache is still shared.
//!
//! 1. **Steps.** Exact first. Otherwise the two sequences are aligned with an
//!    LCS over (line, event, function-name stack), and every row outside the
//!    alignment is put into one of the classes in [`StepClass`] by
//!    [`pre_classify`] and [`classify_gaps`], or left unclassified
//!    (`DIFF`). An aligned pair must agree on every other field (point `func_name`, stdout, `__return__`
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

pub mod analyses;

use crate::jsonv::{self, Json};
use crate::record::{record, Lang};
use engine::decode::{Inputs, StepDecoder};
use engine::frames::{frames_at, CallSites, UNKNOWN};
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{build_model_steps, DISPLAY_CAP};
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
    /// The frames' `frame_id`s (`0x{fp}_{depth}`), parallel to `frames`.
    pub frame_ids: Vec<String>,
    /// The engine's raw step index (engine goldens only).
    pub raw: Option<usize>,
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
        let frame_ids = step
            .get("frames")
            .and_then(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(|f| {
                f.get("frame_id")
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
            frame_ids,
            raw: step.get("raw").and_then(Json::as_f64).map(|r| r as usize),
            stdout: s("stdout").unwrap_or_default(),
            returns,
            error: s("error"),
            label: s("label"),
        }
    }

    /// `line event [f@id, ...]`, for reports.
    pub fn with_ids(&self) -> String {
        let fs: Vec<String> = self
            .frames
            .iter()
            .zip(&self.frame_ids)
            .map(|(f, id)| format!("{}@{id}", f.split('(').next().unwrap_or(f)))
            .collect();
        format!("{} {} [{}]", self.line, self.event, fs.join(", "))
    }

    /// `line event [f, g, ...]`, for reports.
    pub fn short(&self) -> String {
        format!("{} {} [{}]", self.line, self.event, self.frames.join(", "))
    }
}

/// Phase 2 step-sequence differences (old pipeline vs engine). The accepted
/// counts are pinned per case. The old frame ids came from
/// Valgrind's stale guest registers, so these are
/// artefacts of the old sequence that the new log cannot reproduce. Each
/// class's exact rule is documented where it is detected
/// ([`pre_classify`], [`classify_gaps`], [`compare_steps`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StepClass {
    /// Duplicate caller frame and a missing `call` on a first call.
    S1,
    /// Extra `step_line` on a callee's first line after a `call`.
    S2,
    /// Stale-PC step after a return (`X`, callee's line at the caller's
    /// depth) and the caller's call-site step it shields (`Y`).
    S3,
    /// The S3 shapes with only part of the evidence: a call-site step right
    /// after a return with no `X` row, or an `X` row with no `Y`.
    S3b,
    /// Lines the old continuity filter dropped; the engine shows them.
    S4,
    /// The step on a function's last line, which the old trace merged into
    /// its `return` row.
    S4b,
    /// `main`'s prologue shown twice in the old sequence.
    S5,
    /// libc frame names: old `qsort_r` / `msort_with_tmp.part.0`, new `???`.
    S6,
    /// First-call shift: the old `call` lands one row late.
    S7,
    /// An old `call` row whose point `func_name` names the caller.
    S8,
    /// An old `step_line` right before the `exception` row on its line.
    S9,
}

impl StepClass {
    pub const ALL: [StepClass; 11] = [
        StepClass::S1,
        StepClass::S2,
        StepClass::S3,
        StepClass::S3b,
        StepClass::S4,
        StepClass::S4b,
        StepClass::S5,
        StepClass::S6,
        StepClass::S7,
        StepClass::S8,
        StepClass::S9,
    ];

    pub fn name(self) -> &'static str {
        match self {
            StepClass::S1 => "S1",
            StepClass::S2 => "S2",
            StepClass::S3 => "S3",
            StepClass::S3b => "S3b",
            StepClass::S4 => "S4",
            StepClass::S4b => "S4b",
            StepClass::S5 => "S5",
            StepClass::S6 => "S6",
            StepClass::S7 => "S7",
            StepClass::S8 => "S8",
            StepClass::S9 => "S9",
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
    /// For a gap row: the old indices of the aligned rows just before and
    /// just after its gap (`None` at either end of the sequence).
    pub gap: (Option<usize>, Option<usize>),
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

/// A Valgrind backtrace without the code address of each frame ("at
/// 0x4C67468: raise (raise.c:26)"). The address says where the image's libc
/// happens to be laid out and moves with every Ubuntu patch release; the
/// function, file and line must still agree.
fn sans_frame_addresses(error: &str) -> String {
    let line = |l: &str| {
        let body = l.trim_start();
        let (word, rest) = body.split_once(" 0x")?;
        let (addr, what) = rest.split_once(": ")?;
        (matches!(word, "at" | "by") && addr.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| format!("{}{word} {what}", &l[..l.len() - body.len()]))
    };
    error
        .split('\n')
        .map(|l| line(l).unwrap_or_else(|| l.to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether two Valgrind texts say the same, line by line. Addresses are left
/// out, see `sans_frame_addresses`. The image has no debug information for the
/// system's libraries, so a library frame that had a file and line may name
/// the library instead. The program's own frames must keep theirs.
fn errors_agree(old: &str, new: &str) -> bool {
    let (old, new) = (sans_frame_addresses(old), sans_frame_addresses(new));
    let (old, new): (Vec<_>, Vec<_>) = (old.split('\n').collect(), new.split('\n').collect());
    old.len() == new.len()
        && old
            .iter()
            .zip(&new)
            .all(|(o, n)| o == n || lost_library_location(o, n))
}

/// `at raise (raise.c:26)` became `at raise (in /usr/lib/x/libc.so.6)`.
fn lost_library_location(old: &str, new: &str) -> bool {
    // A frame without its address: what comes before the last parenthesis,
    // and what is in it.
    fn frame(l: &str) -> Option<(&str, &str)> {
        let (what, place) = l.strip_suffix(')')?.rsplit_once(" (")?;
        matches!(what.trim_start().split_once(' '), Some(("at" | "by", _))).then_some((what, place))
    }
    let (Some((old_what, old_place)), Some((new_what, new_place))) = (frame(old), frame(new))
    else {
        return false;
    };
    let library_source = old_place.rsplit_once(':').is_some_and(|(file, line)| {
        !matches!(file, "usercode.c" | "usercode.cpp")
            && !line.is_empty()
            && line.bytes().all(|b| b.is_ascii_digit())
    });
    let library = ["in /usr/lib/", "in /lib/"]
        .iter()
        .any(|dir| new_place.starts_with(dir))
        && new_place
            .rsplit('/')
            .next()
            .is_some_and(|name| name.ends_with(".so") || name.contains(".so."));
    old_what == new_what && library_source && library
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
    let errors_agree = match (&o.error, &n.error) {
        (Some(old), Some(new)) => errors_agree(old, new),
        (old, new) => old == new,
    };
    if !errors_agree {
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
        let (o, nw) = (&old[a], &new[b]);
        let return_filled = o.returns.is_empty()
            && !nw.returns.is_empty()
            && d.len() == 1
            && d[0].starts_with("returns ");
        let class = if d.is_empty() {
            (relaxed_key || relaxed_fn).then_some(StepClass::S6)
        } else if d.len() == 1 && d[0].starts_with("func_name ") && s8_pair(o, nw) {
            Some(StepClass::S8)
        } else {
            None
        };
        if return_filled {
            out.improvements
                .push(format!("old {a} new {b}: {} | {}", o.short(), d[0]));
        } else if !d.is_empty() || class.is_some() {
            let what = if d.is_empty() {
                format!("{} ~ {}", o.short(), nw.short())
            } else {
                format!("{} | {}", o.short(), d.join("; "))
            };
            out.notes.push(RowNote {
                side: Side::Pair,
                old: Some(a),
                new: Some(b),
                class,
                gap: (None, None),
                what,
            });
        }
    }
    for (go, gn, next) in &gaps {
        let k = next.unwrap_or(out.pairs.len());
        let before = k.checked_sub(1).map(|p| out.pairs[p]);
        let after = next.map(|p| out.pairs[p]);
        let mut notes = classify_gaps(old, new, &pre, go, gn, (before, after));
        let ctx = |p: Option<(usize, usize)>| {
            p.map_or("-".to_string(), |(i, _)| {
                format!("old#{i} {}", old[i].with_ids())
            })
        };
        for x in &mut notes {
            x.gap = (before.map(|p| p.0), after.map(|p| p.0));
            let _ = write!(x.what, " | between {} and {}", ctx(before), ctx(after));
        }
        out.notes.extend(notes);
    }
    out.notes.sort_by_key(|r| (r.old.or(r.new), r.new));
    out
}

fn names(r: &StepRec) -> &[String] {
    &r.frames
}

fn is(r: &StepRec, event: &str) -> bool {
    r.event == event
}

/// `r`'s frame ids minus the innermost (the caller frames of a callee row).
fn parent_ids(r: &StepRec) -> &[String] {
    &r.frame_ids[..r.frame_ids.len().saturating_sub(1)]
}

/// **S8**: an aligned `call` pair that differs only in the point
/// `func_name`, where the old one names the caller (the stack's second
/// innermost frame) and the engine's names the callee (its innermost).
fn s8_pair(o: &StepRec, n: &StepRec) -> bool {
    let k = o.frames.len();
    is(o, "call") && k >= 2 && o.func_name == o.frames[k - 2] && n.func_name == n.frames[k - 1]
}

/// S3's head row `X`: an old `step_line` right after a `return` row `R`,
/// on R's line, one frame shallower, whose innermost name is still R's
/// innermost name (Valgrind's stale PC was still in the callee after `ret`)
/// while its frame ids are R's caller frames.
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
        && x.frame_ids == parent_ids(r)
}

/// R's call-site line: the line of the last old row at R's caller depth
/// before R's invocation (every row in between is deeper).
fn call_line(old: &[StepRec], r: usize) -> Option<i64> {
    let depth = old[r].frames.len().checked_sub(1)?;
    old[..r]
        .iter()
        .rev()
        .find(|x| x.frames.len() == depth)
        .map(|x| x.line)
}

/// `y` is the caller's step on R's call-site line: a `step_line` with R's
/// caller stack (names and ids) on that line.
fn is_call_site_step(old: &[StepRec], r: usize, y: &StepRec) -> bool {
    let rr = &old[r];
    !rr.frames.is_empty()
        && is(y, "step_line")
        && y.frames == rr.frames[..rr.frames.len() - 1]
        && y.frame_ids == parent_ids(rr)
        && Some(y.line) == call_line(old, r)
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
///   with stack `[main]` and *different* frame ids (`main`'s prologue under
///   the transient id, then the real one).
/// - **S2** a `step_line` equal in line and stack to the row before it,
///   which is a `call`, with the same caller frame ids (the callee's id may
///   differ: the call row's was the transient pre-prologue one, which is why
///   the old first-record-per-line rule kept both).
/// - **S3** an [`s3_head`] row `X` after a `return` `R`, immediately
///   followed by the caller's call-site step `Y` ([`is_call_site_step`],
///   on another line than `X`): both rows. The old same-line-return rule
///   kept `Y` because `X` sat between it and the `return`.
/// - **S3b** (partial S3 evidence, kept apart for approval):
///   - an [`s3_head`] row with no `Y` whose innermost *name* differs from
///     the caller's (a callee name at the caller's frame id, e.g.
///     frog-jump's `[frogJump@<main's id>]`);
///   - a row right after a `return` `R` that is R's caller's call-site step
///     ([`is_call_site_step`]) and whose next row is in the same function:
///     the step the engine's same-line-return rule deletes, which the old
///     rule kept (the shielding stale point is not in the golden).
pub fn pre_classify(old: &[StepRec]) -> Vec<Option<StepClass>> {
    let mut pre = vec![None; old.len()];
    if old.len() >= 2 {
        let (a, b) = (&old[0], &old[1]);
        if is(a, "step_line")
            && is(b, "step_line")
            && a.line == b.line
            && a.frames == ["main"]
            && b.frames == a.frames
            && a.frame_ids != b.frame_ids
        {
            pre[0] = Some(StepClass::S5);
        }
    }
    for i in 1..old.len() {
        if pre[i].is_some() {
            continue;
        }
        let (p, o) = (&old[i - 1], &old[i]);
        if is(o, "step_line")
            && is(p, "call")
            && p.line == o.line
            && p.frames == o.frames
            && parent_ids(p) == parent_ids(o)
        {
            pre[i] = Some(StepClass::S2);
        } else if s3_head(old, i) {
            let parent = &p.frames[..p.frames.len() - 1];
            let y = old
                .get(i + 1)
                .filter(|y| y.line != o.line && is_call_site_step(old, i - 1, y));
            if y.is_some() {
                pre[i] = Some(StepClass::S3);
                pre[i + 1] = Some(StepClass::S3);
            } else if o.frames.last() != parent.last() {
                pre[i] = Some(StepClass::S3b);
            }
        } else if is(p, "return")
            && is_call_site_step(old, i - 1, o)
            && old
                .get(i + 1)
                .is_some_and(|nx| nx.frames.last() == o.frames.last())
        {
            pre[i] = Some(StepClass::S3b);
        }
    }
    pre
}

/// The aligned `(old, new)` pairs just before and just after a gap.
pub type GapBounds = (Option<(usize, usize)>, Option<(usize, usize)>);

/// Classifies the rows of one gap: old-only rows `go` and new-only rows
/// `gn` that lie between the aligned pairs `bounds` = (before, after),
/// each `(old index, new index)`. `pre` is [`pre_classify`] of `old`: those
/// rows keep their class.
///
/// The rules for the other rows (a row no rule covers stays unclassified,
/// i.e. `DIFF`):
///
/// Old-only row `o = old[i]`:
/// - **S1** `o` is a `step_line` whose two innermost frame names are equal
///   (a duplicated caller frame, `[main, main]`, where the callee should
///   be), and the gap's new-only rows include the `call` it stands in for
///   (same line and depth, same frames above the innermost).
/// - **S3b** `o` is an unmatched [`s3_head`] row.
/// - **S7** first-call shift: `o` is a `step_line` with stack `S` on line
///   `L` and frame ids `I`, `old[i + 1]` is an old-only `call` with stack
///   `S + [f]`, frame ids `I + [_]` on line `M`, and the gap's new-only rows
///   have a `call` with that stack on `L` followed directly by a
///   `step_line` with that stack on `M` (Valgrind's stale stack put the
///   callee's entry in the caller's frame; all four rows are S7).
/// - **S9** `o` is a `step_line` and `old[i + 1]` is an `exception` with the
///   same line, stack and frame ids (the old trace had one record per
///   instruction, so the faulting instruction was a second record on the
///   line; the engine's recorder has one step per line run).
///
/// New-only row `n[j]`:
/// - **S1** in a gap with an S1 old row `X`: `n[j]` is the `call` `X`
///   stands in for, or a `step_line` whose stack is `X`'s minus its
///   innermost frame and whose next row is that `call`.
/// - **S7** the new half of an S7 shift (above).
/// - **S4** the old continuity filter dropped it: `n[j]` is a `step_line`
///   with the same stack as `n[j - 1]` and `n[j + 1]` on a new line, it is
///   the gap's only new row and the gap's old rows (if any) are all
///   classified, and the aligned old rows around the gap have the same depth
///   but different frame ids (an id change: the filter drops the first point
///   after one).
/// - **S4b** the `}` step merged into the old `return`: `n[j]` is a
///   `step_line` on another line than the aligned new row before it,
///   followed by the `return` on the same line with the same stack and
///   frame ids, it is the gap's only new row, the gap's old rows (if any) are
///   all classified artefacts, and that `return` is aligned with an old
///   `return` on the same line and stack (so the old trace has no row of
///   its own for the step). The golden
///   carries no frame-id evidence for this shape: the old point it lost is
///   the `ret` after the row, which the golden never shows.
///
/// S6 and S8 are aligned-pair classes (see [`compare_steps`]).
pub fn classify_gaps(
    old: &[StepRec],
    new: &[StepRec],
    pre: &[Option<StepClass>],
    go: &[usize],
    gn: &[usize],
    bounds: GapBounds,
) -> Vec<RowNote> {
    let mut old_class: Vec<Option<StepClass>> = go.iter().map(|&i| pre[i]).collect();
    let mut new_class: Vec<Option<StepClass>> = vec![None; gn.len()];
    let pos_new = |j: usize| gn.iter().position(|&x| x == j);

    // S1
    let mut s1: Vec<usize> = Vec::new();
    for (k, &i) in go.iter().enumerate() {
        let o = &old[i];
        if old_class[k].is_none()
            && is(o, "step_line")
            && o.frames.len() >= 2
            && o.frames[o.frames.len() - 1] == o.frames[o.frames.len() - 2]
            && gn.iter().any(|&j| s1_call_for(o, &new[j]))
        {
            old_class[k] = Some(StepClass::S1);
            s1.push(i);
        }
    }
    let s1_call = |n: &StepRec| s1.iter().any(|&x| s1_call_for(&old[x], n));
    for (k, &j) in gn.iter().enumerate() {
        let n = &new[j];
        if s1_call(n)
            || (is(n, "step_line")
                && new
                    .get(j + 1)
                    .is_some_and(|nx| s1_call(nx) && gn.contains(&(j + 1)))
                && s1
                    .iter()
                    .any(|&x| names(n) == &old[x].frames[..old[x].frames.len() - 1]))
        {
            new_class[k] = Some(StepClass::S1);
        }
    }

    // S7, S9, S3b on the remaining old rows
    for k in 0..go.len() {
        if old_class[k].is_some() {
            continue;
        }
        let i = go[k];
        let o = &old[i];
        if s3_head(old, i) {
            old_class[k] = Some(StepClass::S3b);
            continue;
        }
        if !is(o, "step_line") {
            continue;
        }
        if old.get(i + 1).is_some_and(|x| {
            is(x, "exception")
                && x.line == o.line
                && x.frames == o.frames
                && x.frame_ids == o.frame_ids
        }) {
            old_class[k] = Some(StepClass::S9);
            continue;
        }
        // S7
        let Some(kc) = go.iter().position(|&x| x == i + 1) else {
            continue;
        };
        let c = &old[i + 1];
        if !is(c, "call")
            || old_class[kc].is_some()
            || c.frames.len() != o.frames.len() + 1
            || c.frames[..o.frames.len()] != o.frames[..]
            || parent_ids(c) != &o.frame_ids[..]
        {
            continue;
        }
        let nc = gn
            .iter()
            .copied()
            .find(|&j| is(&new[j], "call") && new[j].line == o.line && new[j].frames == c.frames);
        let Some(nc) = nc else { continue };
        let ns = new
            .get(nc + 1)
            .filter(|x| is(x, "step_line") && x.line == c.line && x.frames == c.frames)
            .and(pos_new(nc + 1));
        if let (Some(ps), Some(pc)) = (ns, pos_new(nc)) {
            old_class[k] = Some(StepClass::S7);
            old_class[kc] = Some(StepClass::S7);
            new_class[pc] = Some(StepClass::S7);
            new_class[ps] = Some(StepClass::S7);
        }
    }

    // S4 / S4b: a gap whose only new row is this one and whose old rows (if
    // any) are all classified artefacts.
    if old_class.iter().all(Option::is_some) && gn.len() == 1 && new_class[0].is_none() {
        let j = gn[0];
        let n = &new[j];
        if let (Some((ob, nb)), Some((oa, na))) = bounds {
            let (before, after) = (&old[ob], &old[oa]);
            let same_stack_around = names(&new[nb]) == names(n) && names(&new[na]) == names(n);
            if is(n, "step_line")
                && nb + 1 == j
                && na == j + 1
                && same_stack_around
                && n.line != new[nb].line
                && before.frames.len() == after.frames.len()
                && before.frame_ids != after.frame_ids
            {
                new_class[0] = Some(StepClass::S4);
            } else if is(n, "step_line")
                && na == j + 1
                && n.line != new[nb].line
                && is(&new[na], "return")
                && new[na].line == n.line
                && new[na].frames == n.frames
                && new[na].frame_ids == n.frame_ids
                && is(after, "return")
                && after.line == n.line
                && after.frames == n.frames
            {
                new_class[0] = Some(StepClass::S4b);
            }
        }
    }

    let mut out = Vec::new();
    for (k, &i) in go.iter().enumerate() {
        out.push(RowNote {
            side: Side::Old,
            old: Some(i),
            new: None,
            class: old_class[k],
            gap: (None, None),
            what: format!("old-only {}", old[i].with_ids()),
        });
    }
    for (k, &j) in gn.iter().enumerate() {
        out.push(RowNote {
            side: Side::New,
            old: None,
            new: Some(j),
            class: new_class[k],
            gap: (None, None),
            what: format!("new-only {}", new[j].with_ids()),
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

/// Where a walked value sits, for the improvement rule.
#[derive(Clone, Copy)]
struct Ctx {
    /// Inside the `children` of a cell whose old `placeholders` is `true`:
    /// every old value there was opaque.
    in_ph_children: bool,
    /// The value is a field of an old cell whose `displayValue` is `"?"`
    /// (or of a placeholder child): its `null`s are placeholders too.
    null_is_placeholder: bool,
}

/// V6: members of a raw `C_STRUCT` whose `C_DATA`
/// number differs only in bytes Memcheck had undefined. The witness is a
/// sibling `["C_ARRAY", same address, …]` of one-byte cells (a union such
/// as `std::string`'s `{ char _M_local_buf[16]; size_type
/// _M_allocated_capacity; }`): its elements read `<UNINITIALIZED>` at the
/// same positions on both sides, the differing bytes lie only there, and
/// the defined bytes agree up to the old side's double rounding. A partly
/// defined word prints whatever its undefined bytes hold, and those hold
/// per-run garbage: the old pipeline itself prints a different value on
/// every run (task-9-report.md, "V6").
fn garbage_members(a: &[Json], b: &[Json]) -> Vec<usize> {
    let tag = |v: &[Json], t: &str| v.first().and_then(Json::as_str) == Some(t);
    if !tag(a, "C_STRUCT") || !tag(b, "C_STRUCT") || a.len() != b.len() {
        return Vec::new();
    }
    fn member(v: &[Json], k: usize) -> Option<(&str, &[Json])> {
        let m = v.get(k)?.as_arr()?;
        Some((m.first()?.as_str()?, m.get(1)?.as_arr()?))
    }
    // Undefined positions of a one-byte C_ARRAY at `addr`, when it is one.
    let undef = |v: &[Json], addr: &str| -> Option<Vec<bool>> {
        (3..v.len()).find_map(|j| {
            let (_, arr) = member(v, j)?;
            if arr.first()?.as_str()? != "C_ARRAY" || arr.get(1)?.as_str()? != addr {
                return None;
            }
            let elems = arr.get(2..)?;
            if elems.len() < 8 {
                return None;
            }
            elems[..8]
                .iter()
                .map(|e| {
                    let e = e.as_arr()?;
                    (e.first()?.as_str()? == "C_DATA")
                        .then(|| e.get(3).and_then(Json::as_str) == Some("<UNINITIALIZED>"))
                })
                .collect()
        })
    };
    let mut out = Vec::new();
    for k in 3..a.len() {
        let (Some((na, va)), Some((nb, vb))) = (member(a, k), member(b, k)) else {
            continue;
        };
        if na != nb || va.len() != 4 || vb.len() != 4 {
            continue;
        }
        let (Some("C_DATA"), Some("C_DATA")) = (va[0].as_str(), vb[0].as_str()) else {
            continue;
        };
        let (Some(x), Some(y)) = (va[3].as_f64(), vb[3].as_f64()) else {
            continue;
        };
        if x == y
            || x < 0.0
            || y < 0.0
            || x >= 18446744073709551616.0
            || y >= 18446744073709551616.0
        {
            continue;
        }
        let (Some(ao), Some(an)) = (va[1].as_str(), vb[1].as_str()) else {
            continue;
        };
        let (Some(uo), Some(un)) = (undef(a, ao), undef(b, an)) else {
            continue;
        };
        if uo != un || !uo.iter().any(|&u| u) {
            continue;
        }
        let (ou, nu) = (x as u64, y as u64);
        let mut cand = nu;
        for (i, &u) in uo.iter().enumerate() {
            if u {
                let m = 0xffu64 << (8 * i);
                cand = (cand & !m) | (ou & m);
            }
        }
        // Both numbers went through a double: allow a few ulps.
        let ulp = |v: f64| 2f64.powi(((v.max(1.0)).log2().floor() as i32 - 52).max(0));
        let tol = 4.0 * ulp(x).max(ulp(y));
        if (cand as f64 - ou as f64).abs() <= tol {
            out.push(k);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn walk(
    o: &Json,
    n: &Json,
    path: &mut String,
    cx: Ctx,
    p: &mut AddrPairing,
    imp: &mut Vec<String>,
    diff: &mut Vec<String>,
    garb: &mut Vec<String>,
) {
    let same = match (o, n) {
        (Json::Str(a), Json::Str(b)) => str_eq(a, b, p),
        (Json::Num(a), Json::Num(b)) => a == b,
        (Json::Bool(a), Json::Bool(b)) => a == b,
        (Json::Null, Json::Null) => true,
        (Json::Arr(a), Json::Arr(b)) => {
            let g = garbage_members(a, b);
            if !g.is_empty() {
                // Compare with the old garbage in place of the new.
                let mut b2 = b.clone();
                for &k in &g {
                    let v = a[k]
                        .as_arr()
                        .and_then(|m| m.get(1))
                        .and_then(|v| v.as_arr())
                        .map(|v| v[3].clone());
                    if let (Some(v), Some(m)) = (v, b2[k].as_arr_mut()) {
                        if let Some(d) = m.get_mut(1).and_then(Json::as_arr_mut) {
                            d[3] = v;
                        }
                    }
                    garb.push(format!("{path}[{k}][1][3]"));
                }
                walk(o, &Json::Arr(b2), path, cx, p, imp, diff, garb);
                return;
            }
            let len = path.len();
            let inner = Ctx {
                null_is_placeholder: cx.in_ph_children,
                ..cx
            };
            for k in 0..a.len().max(b.len()) {
                let _ = write!(path, "[{k}]");
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => walk(x, y, path, inner, p, imp, diff, garb),
                    // More children where the old ones were opaque.
                    (None, Some(_)) if cx.in_ph_children => imp.push(path.clone()),
                    _ => diff.push(path.clone()),
                }
                path.truncate(len);
            }
            return;
        }
        (Json::Obj(a), Json::Obj(b)) => {
            let ph_cell = o.get("placeholders") == Some(&Json::Bool(true));
            let field_cx = Ctx {
                in_ph_children: cx.in_ph_children,
                null_is_placeholder: cx.in_ph_children
                    || o.get("displayValue").and_then(Json::as_str) == Some("?"),
            };
            let mut keys: Vec<&str> = a.iter().chain(b).map(|(k, _)| k.as_str()).collect();
            keys.sort_unstable();
            keys.dedup();
            let len = path.len();
            for k in keys {
                let _ = write!(path, ".{k}");
                let child_cx = Ctx {
                    in_ph_children: cx.in_ph_children || (ph_cell && k == "children"),
                    ..field_cx
                };
                match (o.get(k), n.get(k)) {
                    (Some(x), Some(y)) => walk(x, y, path, child_cx, p, imp, diff, garb),
                    // A value the old side did not have at all.
                    (None, Some(_)) => imp.push(path.clone()),
                    // Only the placeholder flag itself may go away (or any
                    // key of a cell that was itself an opaque child).
                    (Some(_), None) if (ph_cell && k == "placeholders") || cx.in_ph_children => {
                        imp.push(path.clone())
                    }
                    _ => diff.push(path.clone()),
                }
                path.truncate(len);
            }
            return;
        }
        _ => false,
    };
    if !same {
        let placeholder = cx.in_ph_children
            || o.as_str() == Some("?")
            || (matches!(o, Json::Null) && cx.null_is_placeholder);
        if placeholder {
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
/// equal. A difference is an improvement only when:
/// - the old value is the string `"?"`;
/// - the old value is `null` and is a field of a cell whose `displayValue`
///   is `"?"` (elsewhere `address`/`type`/`rawValue: null` is structural);
/// - the key is missing on the old side;
/// - it lies inside the `children` of a cell whose old `placeholders` is
///   `true` (opaque children; extra new children allowed, fewer not); or
/// - it is that cell's own `placeholders` key going away.
///
/// The placeholder cell's own fields (`length`, `displayValue`, `type`,
/// `id`, ...) are compared strictly. Any other difference makes the step a
/// `Diff`.
pub fn compare_memory(old: &Json, new: &Json) -> MemVerdict {
    compare_memory_v6(old, new).0
}

/// [`compare_memory`], with the paths of V6 garbage (see
/// [`garbage_members`]) it compared as equal.
pub fn compare_memory_v6(old: &Json, new: &Json) -> (MemVerdict, Vec<String>) {
    let mut p = AddrPairing::default();
    let (mut imp, mut diff, mut garb) = (Vec::new(), Vec::new(), Vec::new());
    walk(
        old,
        new,
        &mut String::new(),
        Ctx {
            in_ph_children: false,
            null_is_placeholder: false,
        },
        &mut p,
        &mut imp,
        &mut diff,
        &mut garb,
    );
    (compare_verdict(imp, diff), garb)
}

fn compare_verdict(imp: Vec<String>, mut diff: Vec<String>) -> MemVerdict {
    if !diff.is_empty() {
        diff.extend(imp);
        MemVerdict::Diff(diff)
    } else if !imp.is_empty() {
        MemVerdict::Improvement(imp)
    } else {
        MemVerdict::Same
    }
}

// -------------------------------------------------------- memory classes --

/// Classes of memory differences on an aligned pair (old pipeline vs
/// engine). Like the step classes, each names an old-pipeline mechanism and
/// has per-case counts pinned by the Phase 2 gate. Each rule is narrow and documented on [`classify_memory`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemClass {
    /// S5 in memory: the engine's single `main` prologue row is the old
    /// S5 row 0's state (pre-prologue), not row 1's.
    S5,
    /// S6 in memory: libc frames named `???` (their names and ids).
    S6,
    /// A constructor frame shows `this` and parameters where the old trace
    /// showed none (and what only they point to).
    V1,
    /// Stale-register addresses: old cells read at addresses computed from
    /// stale SP/FP, while the old neighbouring rows show the variable at the
    /// engine's address.
    V2,
    /// Stale-PC scope: the innermost frame's cells differ only by variables
    /// on one side (block-scoped locals at a block boundary).
    V3,
    /// S2 in memory: a `call` row's callee copied from the old S2 row
    /// (the callee's prologue, parameters not stored yet).
    V4,
    /// Stale-PC scope at a loop header: the engine's innermost frame leads
    /// with block-scoped locals (`for (int i = …)`'s `i`, not yet
    /// initialised) that the old row lists later or not at all; the next
    /// old row lists them in its leading block group. See
    /// [`classify_memory`].
    V3b,
    /// Undefined-byte garbage in a partly defined word (see
    /// [`garbage_members`]): the old pipeline prints different garbage on
    /// every run.
    V6,
    /// Post-return landing: on a row between a return and the next call
    /// (`for (…) root = insert(root, …)`), the old row shows the next
    /// call's state (its landing point was deleted by the same-line-return
    /// rule because stale frame ids split the line's run), the engine's row
    /// the state right after the return.
    V5,
    /// Stale-FP return row after destructors: on a function's `return`
    /// row the old printer read the frame at a stale frame pointer (its
    /// frame id differs from the row before), so every local is garbage
    /// at one shifted address; the engine reads the real slots, which hold
    /// the previous row's values, except node containers whose nodes the
    /// destructors freed in between (placeholders, same count). See
    /// [`classify_memory`].
    V2d,
    /// Stale-PC scope of a block confined to one line's row: as V3b, but
    /// no neighbouring row on either side shows the block's locals (a
    /// range-for whose whole body is on its own line). See
    /// [`classify_memory`].
    V3c,
    /// Same-slot alias: the old printer found a local by its address, the
    /// first in-scope variable at that address winning (innermost block
    /// first), so a variable sharing a reused stack slot with a
    /// block-scoped one printed as that one (`st` shown as `edge`). See
    /// [`v8`].
    V8,
    /// Stale-PC scope, chained: the old row shows the engine's previous
    /// row's variable set (its PC was the previous step's), where the old
    /// previous row is stale too, so V3's evidence cannot hold. See [`v3d`].
    V3d,
    /// One-past-the-end claim: a pointer just past a heap block's end (a
    /// stale range-for `__for_begin`/`__for_end`) lay in Memcheck's
    /// redzone, which `describe_addr` attributes to the block, so the old
    /// printer claimed it with that pointer's type before its owner did;
    /// the engine claims only addresses inside a block. See [`v9`].
    V9,
    /// Precision loss in the old vector<bool> display. See [`v7`].
    V7,
}

impl MemClass {
    pub const ALL: [MemClass; 15] = [
        MemClass::S5,
        MemClass::S6,
        MemClass::V1,
        MemClass::V2,
        MemClass::V3,
        MemClass::V3b,
        MemClass::V4,
        MemClass::V5,
        MemClass::V6,
        MemClass::V7,
        MemClass::V2d,
        MemClass::V3c,
        MemClass::V8,
        MemClass::V3d,
        MemClass::V9,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MemClass::S5 => "S5m",
            MemClass::S6 => "S6m",
            MemClass::V1 => "V1",
            MemClass::V2 => "V2",
            MemClass::V3 => "V3",
            MemClass::V4 => "V4",
            MemClass::V5 => "V5",
            MemClass::V3b => "V3b",
            MemClass::V6 => "V6",
            MemClass::V7 => "V7",
            MemClass::V2d => "V2d",
            MemClass::V3c => "V3c",
            MemClass::V8 => "V8",
            MemClass::V3d => "V3d",
            MemClass::V9 => "V9",
        }
    }
}

fn arr<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_arr).unwrap_or(&[])
}

fn arr_mut<'a>(j: &'a mut Json, k: &str) -> Option<&'a mut Vec<Json>> {
    j.get_mut(k).and_then(Json::as_arr_mut)
}

fn str_of<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

/// Every cell id under `cells`, pre-order.
fn cell_ids(cells: &[Json], out: &mut HashSet<String>) {
    for c in cells {
        out.insert(str_of(c, "id").to_string());
        cell_ids(arr(c, "children"), out);
    }
}

/// The `targetId`s of the reference cells under `cells`.
fn target_ids<'a>(cells: &'a [Json], out: &mut Vec<&'a str>) {
    for c in cells {
        if let Some(t) = c.get("targetId").and_then(Json::as_str) {
            out.push(t);
        }
        target_ids(arr(c, "children"), out);
    }
}

/// Removes from step memory `m` the frame cells `drop(frame, cell)` picks,
/// then the heap roots only they reach (by `targetId`, transitively), then
/// the links from anything removed.
fn strip_cells(m: &mut Json, mut drop: impl FnMut(usize, &Json) -> bool) {
    let mut removed: HashSet<String> = HashSet::new();
    if let Some(frames) = arr_mut(m, "frames") {
        for (fi, f) in frames.iter_mut().enumerate() {
            if let Some(cells) = arr_mut(f, "cells") {
                let mut keep = Vec::new();
                for c in cells.drain(..) {
                    if drop(fi, &c) {
                        cell_ids(std::slice::from_ref(&c), &mut removed);
                    } else {
                        keep.push(c);
                    }
                }
                *cells = keep;
            }
        }
    }
    if removed.is_empty() {
        return;
    }
    // Heap roots reachable from what is left.
    let heap = arr(m, "heap");
    let mut owner: HashMap<String, usize> = HashMap::new();
    for (r, h) in heap.iter().enumerate() {
        let mut ids = HashSet::new();
        cell_ids(std::slice::from_ref(h), &mut ids);
        for id in ids {
            owner.insert(id, r);
        }
    }
    let mut roots: Vec<&Json> = arr(m, "globals").iter().collect();
    for f in arr(m, "frames") {
        roots.extend(arr(f, "cells"));
    }
    let mut todo: Vec<&str> = Vec::new();
    for c in &roots {
        target_ids(std::slice::from_ref(*c), &mut todo);
    }
    let mut reach: HashSet<usize> = HashSet::new();
    while let Some(t) = todo.pop() {
        if let Some(&r) = owner.get(t) {
            if reach.insert(r) {
                target_ids(std::slice::from_ref(&heap[r]), &mut todo);
            }
        }
    }
    let drop_roots: Vec<usize> = (0..heap.len()).filter(|r| !reach.contains(r)).collect();
    for &r in &drop_roots {
        cell_ids(std::slice::from_ref(&heap[r]), &mut removed);
    }
    if let Some(h) = arr_mut(m, "heap") {
        let mut i = 0;
        h.retain(|_| {
            let k = !drop_roots.contains(&i);
            i += 1;
            k
        });
    }
    if let Some(links) = arr_mut(m, "links") {
        links.retain(|l| !removed.contains(str_of(l, "fromId")));
    }
}

/// `X::X(…)` (template arguments of the class ignored): a constructor.
pub fn is_ctor(name: &str) -> bool {
    let q = name.split('(').next().unwrap_or("");
    let Some((pre, last)) = q.rsplit_once("::") else {
        return false;
    };
    let class = pre.rsplit("::").next().unwrap_or(pre);
    let class = class.split('<').next().unwrap_or(class);
    !last.is_empty() && class == last
}

fn frame_names(m: &Json) -> Vec<&str> {
    arr(m, "frames").iter().map(|f| str_of(f, "name")).collect()
}

/// S6: rename old frames the engine names `???` (with their ids), unless
/// the old name is a user function (`user`).
fn normalise_s6(old: &mut Json, new: &Json, user: &HashSet<String>) -> bool {
    let nn: Vec<String> = frame_names(new).iter().map(|s| s.to_string()).collect();
    let mut hit = false;
    if let Some(frames) = arr_mut(old, "frames") {
        if frames.len() != nn.len() {
            return false;
        }
        for (f, n) in frames.iter_mut().zip(&nn) {
            let name = str_of(f, "name").to_string();
            if n == UNKNOWN
                && name != UNKNOWN
                && !user.contains(&name)
                && arr(f, "cells").is_empty()
            {
                let id = str_of(f, "id").to_string();
                let rest = id.strip_prefix(name.as_str()).unwrap_or(&id).to_string();
                if let Some(v) = f.get_mut("name") {
                    *v = Json::Str(UNKNOWN.into());
                }
                if let Some(v) = f.get_mut("id") {
                    *v = Json::Str(format!("{UNKNOWN}{rest}"));
                }
                hit = true;
            }
        }
    }
    hit
}

/// The facts [`classify_memory`] needs beyond the pair itself.
pub struct MemFacts<'a> {
    pub old: &'a [Json],
    pub new: &'a [Json],
    /// Old rows the step comparison classified, with their class.
    pub old_class: &'a HashMap<usize, StepClass>,
    /// User-code function names: the engine golden's `user_funcs` (every
    /// DWARF subprogram) plus every engine frame name but `???`. S6m never
    /// renames one of these.
    pub user: &'a HashSet<String>,
}

fn parse_hex(s: &str) -> Option<i128> {
    i128::from_str_radix(s.strip_prefix("0x")?, 16).ok()
}

/// The innermost `frame_id` and function of a step.
fn inner_frame(step: &Json) -> (String, String) {
    arr(step, "frames")
        .last()
        .map(|f| {
            (
                str_of(f, "frame_id").to_string(),
                str_of(f, "func").to_string(),
            )
        })
        .unwrap_or_default()
}

/// **V2d** (see [`classify_memory`]) on memories `o` / `n` of pair `(a, b)`.
fn v2d(a: usize, b: usize, o: &Json, n: &Json, f: &MemFacts) -> bool {
    if a == 0 {
        return false;
    }
    let (so, sp, sn) = (&f.old[a], &f.old[a - 1], &f.new[b]);
    if str_of(so, "event") != "return" || str_of(sn, "event") != "return" {
        return false;
    }
    let ((ido, fno), (idp, fnp), (idn, _)) = (inner_frame(so), inner_frame(sp), inner_frame(sn));
    if ido == idp || fno != fnp || idn != idp {
        return false;
    }
    let p = mem(sp);
    let fi = arr(o, "frames").len().saturating_sub(1);
    if arr(n, "frames").len() != fi + 1 || arr(&p, "frames").len() != fi + 1 {
        return false;
    }
    let cells = |m: &Json| {
        arr(m, "frames")
            .get(fi)
            .map(|x| arr(x, "cells").to_vec())
            .unwrap_or_default()
    };
    let (co, cp) = (cells(o), cells(&p));
    let mut cn = cells(n);
    // A return value the old step lacks (the step gate's filled return).
    if cn.last().is_some_and(|c| str_of(c, "name") == "__return__")
        && arr(so, "returns").is_empty()
        && !arr(sn, "returns").is_empty()
    {
        cn.pop();
    }
    let names = |c: &[Json]| {
        c.iter()
            .map(|x| str_of(x, "name").to_string())
            .collect::<Vec<_>>()
    };
    if co.is_empty() || names(&co) != names(&cn) || names(&co) != names(&cp) {
        return false;
    }
    let mut shift: Option<i128> = None;
    for ((x, y), z) in co.iter().zip(&cn).zip(&cp) {
        let (Some(ax), Some(ay), Some(az)) = (
            parse_hex(str_of(x, "address")),
            parse_hex(str_of(y, "address")),
            parse_hex(str_of(z, "address")),
        ) else {
            return false;
        };
        let d = ax - ay;
        if d == 0 || shift.is_some_and(|s| s != d) || az != ay {
            return false;
        }
        shift = Some(d);
        let freed = y.get("placeholders") == Some(&Json::Bool(true))
            && z.get("placeholders").is_none()
            && !str_of(y, "containerKind").is_empty()
            && str_of(y, "containerKind") == str_of(z, "containerKind")
            && y.get("length").is_some()
            && y.get("length") == z.get("length");
        if !freed && !same(z, y) {
            return false;
        }
    }
    let (mut o2, mut n2) = (o.clone(), n.clone());
    strip_cells(&mut o2, |k, _| k == fi);
    strip_cells(&mut n2, |k, _| k == fi);
    same(&o2, &n2)
}

/// `j` without its `id`/`targetId` keys (recursively) and top-level `name`.
fn anonymous(j: &Json) -> Json {
    fn go(j: &Json, top: bool) -> Json {
        match j {
            Json::Obj(kv) => Json::Obj(
                kv.iter()
                    .filter(|(k, _)| k != "id" && k != "targetId" && !(top && k == "name"))
                    .map(|(k, v)| (k.clone(), go(v, false)))
                    .collect(),
            ),
            Json::Arr(v) => Json::Arr(v.iter().map(|x| go(x, false)).collect()),
            other => other.clone(),
        }
    }
    go(j, true)
}

/// **V8** (see [`classify_memory`]): the old printer looked a local up by
/// its address (`pg_traverse_local_var`: the first in-scope variable whose
/// location holds the address, innermost scope first), so a variable in a
/// slot GCC reuses for a block-scoped one printed as that one.
///
/// The engine's cell `Y` is checked too: on the nearest engine row (by
/// distance from `b`, same frame id) where the variable is not aliased (no
/// other cell of its frame at its address), its cell must have `Y`'s type
/// (the declared type) and kind, and that type must differ from old `Y`'s
/// (the alias's). Its value is not compared: the slot is the alias's, so the
/// bytes change with it.
fn v8(b: usize, o: &Json, n: &Json, f: &MemFacts) -> bool {
    let mut alias: HashSet<(usize, String)> = HashSet::new();
    for (fi, (fo, fnw)) in arr(o, "frames").iter().zip(arr(n, "frames")).enumerate() {
        let (co, cn) = (arr(fo, "cells"), arr(fnw, "cells"));
        if co.len() != cn.len()
            || co
                .iter()
                .zip(cn)
                .any(|(x, y)| str_of(x, "name") != str_of(y, "name"))
        {
            continue;
        }
        for (k, (x, y)) in co.iter().zip(cn).enumerate() {
            let ax = str_of(x, "address");
            if same(x, y) || ax.is_empty() || ax != str_of(y, "address") {
                continue;
            }
            let ox = anonymous(x);
            let found = co[..k]
                .iter()
                .zip(cn)
                .any(|(e, en)| str_of(e, "address") == ax && anonymous(e) == ox && same(e, en));
            let fid = str_of(fnw, "id");
            let checked = found
                && unaliased_cell(f.new, b, fi, fid, str_of(y, "name"), ax).is_some_and(|r| {
                    str_of(&r, "type") == str_of(y, "type")
                        && str_of(&r, "kind") == str_of(y, "kind")
                        && str_of(y, "type") != str_of(x, "type")
                });
            if !checked {
                return false;
            }
            alias.insert((fi, str_of(x, "name").to_string()));
        }
    }
    if alias.is_empty() {
        return false;
    }
    let (mut o2, mut n2) = (o.clone(), n.clone());
    let pick = |fi: usize, c: &Json| alias.contains(&(fi, str_of(c, "name").to_string()));
    strip_cells(&mut o2, pick);
    strip_cells(&mut n2, pick);
    same(&o2, &n2)
}

/// The cell `name` at `addr` in frame `fi` (id `fid`) of the engine row
/// nearest `b` (excluding `b`) where no other cell of that frame shares
/// the address.
fn unaliased_cell(
    rows: &[Json],
    b: usize,
    fi: usize,
    fid: &str,
    name: &str,
    addr: &str,
) -> Option<Json> {
    for d in 1..rows.len() {
        for k in [b.checked_sub(d), b.checked_add(d)].into_iter().flatten() {
            let Some(r) = rows.get(k) else { continue };
            let m = mem(r);
            let Some(fr) = arr(&m, "frames").get(fi) else {
                continue;
            };
            if str_of(fr, "id") != fid {
                continue;
            }
            let cells = arr(fr, "cells");
            let at: Vec<&Json> = cells
                .iter()
                .filter(|c| str_of(c, "address") == addr)
                .collect();
            if let [c] = at[..] {
                if str_of(c, "name") == name {
                    return Some(c.clone());
                }
            }
        }
    }
    None
}

/// Names of the innermost frame's cells.
fn inner_names(m: &Json) -> Vec<String> {
    arr(m, "frames")
        .last()
        .map(|f| {
            arr(f, "cells")
                .iter()
                .map(|c| str_of(c, "name").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// **V3d** (see [`classify_memory`]).
fn v3d(b: usize, o: &Json, n: &Json, f: &MemFacts) -> bool {
    let Some(prev) = b.checked_sub(1).and_then(|i| f.new.get(i)) else {
        return false;
    };
    let (lo, ln) = (inner_names(o), inner_names(n));
    if lo.len() <= ln.len() || lo[lo.len() - ln.len()..] != ln[..] {
        return false;
    }
    let k = arr(o, "frames").len().saturating_sub(1);
    let pm = mem(prev);
    let fname = |m: &Json| {
        arr(m, "frames")
            .last()
            .map(|x| str_of(x, "name").to_string())
    };
    if arr(n, "frames").len() != k + 1
        || arr(&pm, "frames").len() != k + 1
        || fname(&pm) != fname(n)
        || inner_names(&pm) != lo
    {
        return false;
    }
    let e: Vec<String> = lo[..lo.len() - ln.len()].to_vec();
    let (mut o2, mut n2) = (o.clone(), n.clone());
    let drop = |fi: usize, c: &Json| fi == k && e.iter().any(|v| v == str_of(c, "name"));
    strip_cells(&mut o2, drop);
    strip_cells(&mut n2, drop);
    same(&o2, &n2)
}

/// Every `targetAddress` under `j`.
fn target_addrs(j: &Json, out: &mut HashSet<i128>) {
    match j {
        Json::Obj(kv) => {
            for (k, v) in kv {
                if k == "targetAddress" {
                    if let Some(x) = v.as_str().and_then(parse_hex) {
                        out.insert(x);
                    }
                } else {
                    target_addrs(v, out);
                }
            }
        }
        Json::Arr(v) => v.iter().for_each(|x| target_addrs(x, out)),
        _ => {}
    }
}

/// The two words of `big` in stl/vector-bool.cpp are MAX and MAX
/// (MAX - 2 after line 7). JS renders all of these as 18446744073709552000,
/// leaving just bits 7 and 8 set in the low 64 bits. Check the entire old
/// pattern and independently derive all 70 expected bits from the source.
/// Comparing the corrected copy still checks ids, metadata and every other cell.
fn v7(step: &Json, old: &Json, new: &Json) -> Option<()> {
    let line = step.get("line")?.as_f64()?;
    if str_of(step, "event") != "step_line" || !matches!(line, 7.0 | 8.0 | 9.0 | 10.0) {
        return None;
    }
    let [frame] = arr(old, "frames") else {
        return None;
    };
    if str_of(frame, "name") != "main" {
        return None;
    }
    let index = arr(frame, "cells").iter().position(|c| {
        str_of(c, "name") == "big"
            && str_of(c, "containerKind") == "vector"
            && str_of(c, "elementType") == "bool"
            && arr(c, "children").len() == 70
    })?;
    let mut corrected = old.clone();
    let frame = arr_mut(&mut corrected, "frames")?.first_mut()?;
    let big = arr_mut(frame, "cells")?.get_mut(index)?;
    for (i, child) in arr_mut(big, "children")?.iter_mut().enumerate() {
        let rounded = matches!(i, 7 | 8);
        if child.get("rawValue") != Some(&Json::Bool(rounded))
            || str_of(child, "displayValue") != rounded.to_string()
        {
            return None;
        }
        let expected = line == 7.0 || i != 65;
        *child.get_mut("rawValue")? = Json::Bool(expected);
        *child.get_mut("displayValue")? = Json::Str(expected.to_string());
    }
    same(&corrected, new).then_some(())
}

/// **V9** (see [`classify_memory`]).
fn v9(a: usize, o: &Json, n: &Json, f: &MemFacts) -> bool {
    let Some(prev) = a.checked_sub(1).and_then(|i| f.old.get(i)).map(mem) else {
        return false;
    };
    let mut targets = HashSet::new();
    target_addrs(o, &mut targets);
    let roots = |m: &Json| -> Vec<(usize, Vec<Json>)> {
        let mut v = vec![(usize::MAX, arr(m, "globals").to_vec())];
        v.extend(
            arr(m, "frames")
                .iter()
                .enumerate()
                .map(|(i, fr)| (i, arr(fr, "cells").to_vec())),
        );
        v
    };
    let (ro, rn, rp) = (roots(o), roots(n), roots(&prev));
    let mut picked: HashSet<(usize, String)> = HashSet::new();
    for ((fi, co), (_, cn)) in ro.iter().zip(&rn) {
        for x in co {
            let name = str_of(x, "name");
            let Some(y) = cn.iter().find(|c| str_of(c, "name") == name) else {
                continue;
            };
            if same(x, y) {
                continue;
            }
            if str_of(x, "address") != str_of(y, "address") || str_of(x, "kind") != "container" {
                return false;
            }
            let addrs: Vec<i128> = arr(x, "children")
                .iter()
                .filter_map(|c| parse_hex(str_of(c, "address")))
                .collect();
            if addrs.len() < 2 || addrs.len() != arr(x, "children").len() {
                return false;
            }
            let stride = addrs[1] - addrs[0];
            if stride <= 0 || addrs.windows(2).any(|w| w[1] - w[0] != stride) {
                return false;
            }
            if !targets.contains(&(addrs[addrs.len() - 1] + stride)) {
                return false;
            }
            let before = rp
                .iter()
                .find(|(k, _)| k == fi)
                .and_then(|(_, c)| c.iter().find(|c| str_of(c, "name") == name));
            if !before.is_some_and(|p| same(p, y)) {
                return false;
            }
            picked.insert((*fi, name.to_string()));
        }
    }
    if picked.is_empty() || picked.iter().any(|(fi, _)| *fi == usize::MAX) {
        return false;
    }
    let (mut o2, mut n2) = (o.clone(), n.clone());
    let pick = |fi: usize, c: &Json| picked.contains(&(fi, str_of(c, "name").to_string()));
    strip_cells(&mut o2, pick);
    strip_cells(&mut n2, pick);
    same(&o2, &n2)
}

fn mem(step: &Json) -> Json {
    step.get("memory").cloned().unwrap_or(Json::Null)
}

fn same(o: &Json, n: &Json) -> bool {
    matches!(compare_memory(o, n), MemVerdict::Same)
}

/// Classifies the memory difference of the aligned pair `(a, b)`, or `None`
/// (a `DIFF`). Normalisations apply first, then one exclusive class:
///
/// - **S6m** (normalisation): an old frame with no cells at a position the
///   engine names `???`, whose name is not a user function
///   ([`MemFacts::user`]), takes the name `???` (and the matching id).
/// - **V1** (normalisation): a frame whose old name is a constructor
///   ([`is_ctor`]), with no old cells and some new ones, loses its new
///   cells, the heap roots only they reach, and their links.
/// - **S5m**: `(a, b) = (1, 0)`, old row 0 is S5, and the new memory equals
///   old row 0's.
/// - **V4**: old row `a` is a `call` whose next row is S2, new row `b` is a
///   `call`, old row `a`'s innermost frame equals old row `a + 1`'s (the
///   copy `fix_call_frames` made), the engine's innermost frame equals the
///   innermost frame of the first old row after the S2 run (what the engine
///   copied: the callee once its parameters are stored), and without the
///   innermost frame on both sides the memories are equal.
/// - **V2**: in some frame with the same cell names on both sides, a
///   top-level cell's old address differs from its new address, an old
///   neighbour row (`a - 1` or `a + 1`) shows the same frame's cell of that
///   name at the new address, and the engine's cell either equals that
///   neighbour's cell or is `<UNINITIALIZED>` where the old cell read
///   `<UNALLOCATED>` (the slot allocated but not yet written). Without those
///   cells (both sides) the memories are equal.
/// - **V3**: the innermost frames' cell names differ, the extra names are
///   all on one side and lead its list (block-scoped locals come first),
///   the rest equals the other side's list, which has a cell other than
///   `__return__`; the side with the extras shows the variable set (less
///   `__return__`) of the adjacent old row of the same function (old
///   `a - 1` when the old row has the extras, old `a + 1` when the engine
///   does); and without the extra cells the memories are equal.
/// - **V3b**: the engine's innermost cell list starts with names `X` (up to
///   the old list's first name), every one `<UNINITIALIZED>`; without `X`
///   both lists name the same cells in the same order (the old one may
///   list `X` later, among the out-of-scope keys, or not at all); old row
///   `a + 1` is the same function at the same depth and lists every name of
///   `X` before the first of the rest (its pc reached the block); and
///   without the cells named `X` in the innermost frame the memories are
///   equal. This is V3's mechanism where the next line enters a nested
///   block too, so V3's whole-set evidence cannot hold.
/// - **V2d**: old row `a` and new row `b` are `return`s; old row `a`'s
///   innermost frame id differs from old row `a - 1`'s (same function),
///   whose id the engine's row has; the old innermost cells are old
///   `a - 1`'s names (the engine may add `__return__` only when the old
///   step has no return value), each at the engine's address plus one
///   nonzero shift; old `a - 1` shows each at the engine's address, and the
///   engine's cell equals old `a - 1`'s, or is a node container with
///   `placeholders` and the length old `a - 1`'s real container had (its
///   nodes freed by the destructors since); and without the innermost
///   cells the memories are equal. See [`v2d`].
/// - **V3c**: V3b's conditions on the engine's leading `<UNINITIALIZED>`
///   names `X`, but in place of old `a + 1` listing them: none of old rows
///   `a - 1`, `a + 1` and new rows `b - 1`, `b + 1` lists any name of `X`
///   in its innermost frame (the block is confined to this line's row; its
///   first instruction is the line's, the old stale PC the line before).
/// - **V8**: in frames with the same cell names, every differing top-level
///   cell `Y` has the same address on both sides, an earlier old cell `E`
///   of that frame at that address equals old `Y` up to names and ids, and
///   the engine's `E` equals old `E`; the engine's `Y` has the type and
///   kind of its cell on the nearest engine row where it is not aliased,
///   a type other than old `Y`'s; without the `Y`s the memories are
///   equal. See [`v8`].
/// - **V3d**: the old innermost names are names `E` followed by the
///   engine's, `E` not empty; new row `b - 1` is the same function at the
///   same depth and its innermost names equal old row `a`'s (the old PC was
///   the previous step's); without `E` the memories are equal.
/// - **V7**: exact packed booleans after rounding in the old display (see [`v7`]).
/// - **V9**: every differing top-level cell has the same name and address
///   on both sides; old shows it as a container whose children sit at one
///   stride from its first child, and some old reference cell targets the
///   address one stride past its last child (the block's end); the
///   engine's cell equals the same frame's cell of that name on old row
///   `a - 1`; without those cells the memories are equal.
/// - **V5**: rows `a`/`b` are `step_line`s right after a `return` and right
///   before a `call`, on both sides; old row `a`'s memory
///   equals old row `a + 1`'s without its callee frame (the next call's
///   state), and new row `b`'s equals new row `b - 1`'s without its
///   returning frame (the state right after the return).
pub fn classify_memory(a: usize, b: usize, f: &MemFacts) -> Option<Vec<MemClass>> {
    let mut o = mem(&f.old[a]);
    let mut n = mem(&f.new[b]);
    let mut cls = Vec::new();
    if normalise_s6(&mut o, &n, f.user) {
        cls.push(MemClass::S6);
    }
    let ctor: Vec<usize> = arr(&o, "frames")
        .iter()
        .zip(arr(&n, "frames"))
        .enumerate()
        .filter(|(_, (fo, fnw))| {
            is_ctor(str_of(fo, "name"))
                && arr(fo, "cells").is_empty()
                && !arr(fnw, "cells").is_empty()
        })
        .map(|(i, _)| i)
        .collect();
    if !ctor.is_empty() {
        strip_cells(&mut n, |fi, _| ctor.contains(&fi));
        cls.push(MemClass::V1);
    }
    if same(&o, &n) {
        return (!cls.is_empty()).then_some(cls);
    }
    // S5m
    if a == 1 && b == 0 && f.old_class.get(&0) == Some(&StepClass::S5) {
        let o0 = mem(&f.old[0]);
        if same(&o0, &n) {
            cls.push(MemClass::S5);
            return Some(cls);
        }
    }
    // V4
    let ev = |s: &Json| str_of(s, "event").to_string();
    if ev(&f.old[a]) == "call"
        && ev(&f.new[b]) == "call"
        && f.old_class.get(&(a + 1)) == Some(&StepClass::S2)
    {
        let inner = |m: &Json| arr(m, "frames").last().cloned();
        let next = mem(&f.old[a + 1]);
        // The old row after the S2 run: the callee's state once its
        // parameters are stored, which is what the engine copied.
        let mut r = a + 1;
        while f.old_class.get(&r) == Some(&StepClass::S2) {
            r += 1;
        }
        let after = f.old.get(r).map(mem).and_then(|m| inner(&m));
        let engine = inner(&n);
        let depth = |m: &Json| arr(m, "frames").len();
        let evidence = match (&after, &engine) {
            (Some(x), Some(y)) => {
                f.old.get(r).is_some_and(|s| depth(&mem(s)) == depth(&n)) && same(x, y)
            }
            _ => false,
        };
        if evidence && inner(&mem(&f.old[a])) == inner(&next) {
            let (mut o2, mut n2) = (o.clone(), n.clone());
            let k = arr(&o2, "frames").len().saturating_sub(1);
            strip_cells(&mut o2, |fi, _| fi == k);
            strip_cells(&mut n2, |fi, _| fi == k);
            if same(&o2, &n2) {
                cls.push(MemClass::V4);
                return Some(cls);
            }
        }
    }
    // V2
    {
        let mut stale: HashSet<(usize, String)> = HashSet::new();
        for (fi, (fo, fnw)) in arr(&o, "frames").iter().zip(arr(&n, "frames")).enumerate() {
            let (co, cn) = (arr(fo, "cells"), arr(fnw, "cells"));
            let names = |c: &[Json]| {
                c.iter()
                    .map(|x| str_of(x, "name").to_string())
                    .collect::<Vec<_>>()
            };
            if names(co) != names(cn) {
                continue;
            }
            for (x, y) in co.iter().zip(cn) {
                let (ax, ay) = (str_of(x, "address"), str_of(y, "address"));
                if ax == ay {
                    continue;
                }
                let name = str_of(x, "name");
                // The neighbours' cells of that name at the engine's address.
                let mut seen: Vec<Json> = Vec::new();
                for k in [a.wrapping_sub(1), a + 1] {
                    let Some(m) = f.old.get(k).map(mem) else {
                        continue;
                    };
                    if let Some(fr) = arr(&m, "frames").get(fi) {
                        seen.extend(
                            arr(fr, "cells")
                                .iter()
                                .filter(|c| str_of(c, "name") == name && str_of(c, "address") == ay)
                                .cloned(),
                        );
                    }
                }
                if seen.is_empty() {
                    continue;
                }
                // The engine's value is checked too: it equals the
                // neighbour's cell, or the old cell read unaddressable
                // stack and the engine's slot is allocated but unset.
                let dv = |c: &Json| str_of(c, "displayValue").to_string();
                let equal = seen.iter().any(|c| same(c, y));
                let unset = dv(x) == "<UNALLOCATED>" && dv(y) == "<UNINITIALIZED>";
                if equal || unset {
                    stale.insert((fi, name.to_string()));
                }
            }
        }
        if !stale.is_empty() {
            let (mut o2, mut n2) = (o.clone(), n.clone());
            let pick = |fi: usize, c: &Json| stale.contains(&(fi, str_of(c, "name").to_string()));
            strip_cells(&mut o2, pick);
            strip_cells(&mut n2, pick);
            if same(&o2, &n2) {
                cls.push(MemClass::V2);
                return Some(cls);
            }
        }
    }
    // V2d
    if v2d(a, b, &o, &n, f) {
        cls.push(MemClass::V2d);
        return Some(cls);
    }
    // V8
    if v8(b, &o, &n, f) {
        cls.push(MemClass::V8);
        return Some(cls);
    }
    // V3
    {
        let last = |m: &Json| -> Vec<String> {
            arr(m, "frames")
                .last()
                .map(|f| {
                    arr(f, "cells")
                        .iter()
                        .map(|c| str_of(c, "name").to_string())
                        .collect()
                })
                .unwrap_or_default()
        };
        let ret = |v: Vec<String>| -> Vec<String> {
            v.into_iter().filter(|x| x != "__return__").collect()
        };
        let (lo, ln) = (last(&o), last(&n));
        let only_o: Vec<&String> = lo.iter().filter(|x| !ln.contains(x)).collect();
        let only_n: Vec<&String> = ln.iter().filter(|x| !lo.contains(x)).collect();
        let shared_o: Vec<&String> = lo.iter().filter(|x| ln.contains(x)).collect();
        let shared_n: Vec<&String> = ln.iter().filter(|x| lo.contains(x)).collect();
        let k = arr(&o, "frames").len().saturating_sub(1);
        // Block-scoped locals are listed first (innermost block first), so
        // the extras must lead the longer list, after which it is the
        // shorter one; and the shorter one is not empty.
        let (long, short, extra) = if only_n.is_empty() {
            (&lo, &ln, only_o.len())
        } else {
            (&ln, &lo, only_n.len())
        };
        // Stale-PC evidence: the side with the extras shows the variable
        // set of an adjacent old row of the same frame (old `a - 1` when the
        // old row has them, from the earlier pc it was evaluated at; old
        // `a + 1` when the engine has them, once the old pc caught up).
        let name_of = |m: &Json| {
            arr(m, "frames")
                .last()
                .map(|f| str_of(f, "name").to_string())
        };
        let adj = if only_n.is_empty() {
            a.checked_sub(1)
        } else {
            Some(a + 1)
        };
        let adjacent = adj.and_then(|k| f.old.get(k)).map(mem);
        let evidence = adjacent.as_ref().is_some_and(|m| {
            arr(m, "frames").len() == k + 1
                && name_of(m) == name_of(&o)
                && ret(last(m)) == ret(long.clone())
        });
        if (only_o.is_empty() != only_n.is_empty())
            && shared_o == shared_n
            && !ret(short.clone()).is_empty()
            && long[extra..] == short[..]
            && arr(&n, "frames").len() == k + 1
            && evidence
        {
            let (mut o2, mut n2) = (o.clone(), n.clone());
            strip_cells(&mut o2, |fi, c| {
                fi == k && !ln.iter().any(|x| x == str_of(c, "name"))
            });
            strip_cells(&mut n2, |fi, c| {
                fi == k && !lo.iter().any(|x| x == str_of(c, "name"))
            });
            if same(&o2, &n2) {
                cls.push(MemClass::V3);
                return Some(cls);
            }
        }
    }
    // V3d
    if v3d(b, &o, &n, f) {
        cls.push(MemClass::V3d);
        return Some(cls);
    }
    if v7(&f.old[a], &o, &n).is_some() {
        cls.push(MemClass::V7);
        return Some(cls);
    }
    // V9
    if v9(a, &o, &n, f) {
        cls.push(MemClass::V9);
        return Some(cls);
    }
    // V3b
    {
        let k = arr(&o, "frames").len().saturating_sub(1);
        let cells = |m: &Json| -> Vec<Json> {
            arr(m, "frames")
                .last()
                .map(|f| arr(f, "cells").to_vec())
                .unwrap_or_default()
        };
        let names = |c: &[Json]| -> Vec<String> {
            c.iter().map(|x| str_of(x, "name").to_string()).collect()
        };
        let fname = |m: &Json| {
            arr(m, "frames")
                .last()
                .map(|f| str_of(f, "name").to_string())
        };
        let (co, cn) = (cells(&o), cells(&n));
        let (lo, ln) = (names(&co), names(&cn));
        let p = lo
            .first()
            .and_then(|f| ln.iter().position(|x| x == f))
            .unwrap_or(0);
        let x: Vec<&String> = ln[..p].iter().collect();
        let rest = |l: &[String]| -> Vec<String> {
            l.iter().filter(|v| !x.contains(v)).cloned().collect()
        };
        let next = f.old.get(a + 1).map(mem);
        let evidence = next.as_ref().is_some_and(|m| {
            let ln2 = names(&cells(m));
            let first_rest = ln[p..].first();
            let lim = first_rest
                .and_then(|r| ln2.iter().position(|v| v == r))
                .unwrap_or(ln2.len());
            arr(m, "frames").len() == k + 1
                && fname(m) == fname(&o)
                && x.iter().all(|v| ln2[..lim].contains(v))
        });
        // V3c: no neighbouring row on either side shows any of `X` (the
        // block lies within this one line's row).
        let absent = |rows: &[Json], i: Option<usize>| {
            i.and_then(|i| rows.get(i)).is_some_and(|r| {
                let l = names(&cells(&mem(r)));
                x.iter().all(|v| !l.contains(v))
            })
        };
        let confined = absent(f.old, a.checked_sub(1))
            && absent(f.old, Some(a + 1))
            && absent(f.new, b.checked_sub(1))
            && absent(f.new, Some(b + 1));
        if !x.is_empty()
            && arr(&n, "frames").len() == k + 1
            && fname(&n) == fname(&o)
            && cn[..p]
                .iter()
                .all(|c| str_of(c, "displayValue") == "<UNINITIALIZED>")
            && rest(&lo) == rest(&ln)
            && !rest(&ln).is_empty()
            && (evidence || confined)
        {
            let (mut o2, mut n2) = (o.clone(), n.clone());
            let drop = |fi: usize, c: &Json| fi == k && x.iter().any(|v| *v == str_of(c, "name"));
            strip_cells(&mut o2, drop);
            strip_cells(&mut n2, drop);
            if same(&o2, &n2) {
                cls.push(if evidence {
                    MemClass::V3b
                } else {
                    MemClass::V3c
                });
                return Some(cls);
            }
        }
    }
    // V5
    let at = |s: &[Json], i: usize, e: &str| s.get(i).is_some_and(|x| str_of(x, "event") == e);
    if a > 0
        && b > 0
        && at(f.old, a - 1, "return")
        && at(f.new, b - 1, "return")
        && at(f.old, a, "step_line")
        && at(f.new, b, "step_line")
        && at(f.old, a + 1, "call")
        && at(f.new, b + 1, "call")
    {
        let without_last = |m: Json| -> Json {
            let mut m = m;
            let k = arr(&m, "frames").len().saturating_sub(1);
            strip_cells(&mut m, |fi, _| fi == k);
            if let Some(fr) = arr_mut(&mut m, "frames") {
                fr.truncate(k);
            }
            m
        };
        let depth = |m: &Json| arr(m, "frames").len();
        let next_call = without_last(mem(&f.old[a + 1]));
        let landing = without_last(mem(&f.new[b - 1]));
        if depth(&next_call) == depth(&o)
            && depth(&landing) == depth(&n)
            && same(&o, &next_call)
            && same(&landing, &n)
        {
            cls.push(MemClass::V5);
            return Some(cls);
        }
    }
    None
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
    /// (old index, new index, classes) of classified memory differences.
    pub mem_classes: Vec<(usize, usize, Vec<MemClass>)>,
    pub note: String,
    pub unimplemented: Vec<analyses::Kind>,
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
            mem_classes: Vec::new(),
            note,
            unimplemented: Vec::new(),
        }
    }

    /// Pairs per memory class.
    pub fn mem_class_counts(&self) -> BTreeMap<MemClass, usize> {
        let mut m = BTreeMap::new();
        for (_, _, cs) in &self.mem_classes {
            for c in cs {
                *m.entry(*c).or_insert(0) += 1;
            }
        }
        m
    }

    /// `OK`, `STEP-CLASSIFIED(S1,S3,V1)`, `IMPROVEMENT`, `DIFF` or `FAIL`.
    pub fn label(&self) -> String {
        match self.verdict {
            Verdict::Ok => "OK".into(),
            Verdict::Fail if !self.unimplemented.is_empty() => "FAIL(unimplemented)".into(),
            Verdict::Fail => "FAIL".into(),
            Verdict::Diff => "DIFF".into(),
            Verdict::Classified | Verdict::Improvement => {
                let mut classes: Vec<&str> =
                    self.steps.class_counts().keys().map(|c| c.name()).collect();
                classes.extend(self.mem_class_counts().keys().map(|c| c.name()));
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

/// [`MemFacts::user`] of an engine golden.
pub fn user_funcs(new: &Json) -> HashSet<String> {
    let mut user: HashSet<String> = new
        .get("user_funcs")
        .and_then(Json::as_arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(|n| n.as_str().map(str::to_string))
        .collect();
    for st in steps_of(new) {
        for f in arr(st, "frames") {
            let name = str_of(f, "func");
            if !name.is_empty() && name != UNKNOWN {
                user.insert(name.to_string());
            }
        }
    }
    user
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
        mem_classes: Vec::new(),
        note: String::new(),
        unimplemented: Vec::new(),
        steps,
    };
    if !steps_only {
        let old_class: HashMap<usize, StepClass> = r
            .steps
            .notes
            .iter()
            .filter(|n| n.side == Side::Old)
            .filter_map(|n| Some((n.old?, n.class?)))
            .collect();
        let user = user_funcs(new);
        let facts = MemFacts {
            old: os,
            new: ns,
            old_class: &old_class,
            user: &user,
        };
        for &(a, b) in &r.steps.pairs {
            let (Some(om), Some(nm)) = (os[a].get("memory"), ns[b].get("memory")) else {
                continue;
            };
            let (v, garb) = compare_memory_v6(om, nm);
            let v6 = !garb.is_empty();
            match v {
                MemVerdict::Same if v6 => r.mem_classes.push((a, b, vec![MemClass::V6])),
                MemVerdict::Same => {}
                MemVerdict::Improvement(p) => r.improvements.push((a, p)),
                MemVerdict::Diff(p) => match classify_memory(a, b, &facts) {
                    Some(mut c) => {
                        if v6 {
                            c.push(MemClass::V6);
                        }
                        r.mem_classes.push((a, b, c))
                    }
                    None => r.mem_diffs.push((a, p)),
                },
            }
        }
    }
    r.verdict = if r.steps.unclassified().next().is_some() || !r.mem_diffs.is_empty() {
        Verdict::Diff
    } else if !r.improvements.is_empty() || !r.steps.improvements.is_empty() {
        Verdict::Improvement
    } else if !r.steps.exact() || !r.mem_classes.is_empty() {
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

/// Writes the engine's steps for `exe` + `log` in the golden format.
/// `end_error` is the run's "Process terminating" text
/// ([`crate::record::Recording::end_error`]).
pub fn run_engine(
    exe: &[u8],
    log: &[u8],
    source: &str,
    end_error: Option<&str>,
) -> Result<EngineRun, String> {
    let prog = Program::load(exe, log).map_err(|e| e.to_string())?;
    let trace = prog.trace(log).map_err(|e| e.to_string())?;
    let (model, syms) = (&prog.model, &prog.syms);
    let sites = CallSites::build(&trace, syms);

    let inp = Inputs {
        trace: &trace,
        model,
        syms,
        sites: &sites,
    };
    let t0 = Instant::now();
    let seq = build_model_steps(inp, source, end_error, DISPLAY_CAP);
    let steps_time = t0.elapsed();

    let mut dec = StepDecoder::default();
    let mut arena = CellArena::default();
    let mut w = JsonWriter::new();
    let mut interior_unknown = 0;
    w.begin_object();
    // The display name of every DWARF subprogram (user code), for the
    // S6m rule: an old frame with one of these names is never libc's.
    w.key("user_funcs");
    w.begin_array();
    for f in model.funcs() {
        if let Some(name) = syms.name_at(f.lo) {
            w.string(name);
        }
    }
    w.end_array();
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
        w.key("raw");
        w.u64(row.raw as u64);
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
        let mem = dec.decode_step(inp, &seq, i, &mut arena);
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
    let fixtures = repo.join("tests/fixtures");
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
    let extras = repo.join("tests/equivalence");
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
    /// `--group` (repeatable).
    pub groups: Vec<String>,
    /// `--only` names (`name` or `group__name`).
    pub only: Vec<String>,
    pub steps_only: bool,
    /// Empty selects the original steps and memory gate.
    pub analyses: Vec<analyses::Kind>,
    /// Also write each engine golden to `<cache>/engine/<key>.json`.
    pub dump: bool,
    pub jobs: usize,
}

pub fn cache_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("CPP_TUTOR_GATE_DIR").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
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
    if !opts.analyses.is_empty() {
        out.result = analyses::run_case(case, cache, opts).unwrap_or_else(CaseResult::fail);
        return out;
    }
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
        match run_engine(&exe, &log, &case.source, rec.end_error.as_deref()) {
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

fn only_matches(c: &Case, opts: &Options) -> bool {
    opts.only.iter().any(|o| *o == c.name || *o == c.key())
}

/// Case selection. With no `--group`, every case (narrowed by `--only` when
/// given). A listed group contributes all its cases, or only its `--only`
/// cases when some `--only` name belongs to it; an `--only` name in an
/// unlisted group adds that case. So `--group stl --only deque --group dp`
/// is stl's `deque` plus all of dp, and `--group ub --only ptr_literals` is
/// all of ub plus the extra `ptr_literals`.
pub fn selected(c: &Case, all: &[Case], opts: &Options) -> bool {
    if opts.groups.is_empty() {
        return opts.only.is_empty() || only_matches(c, opts);
    }
    if opts.groups.contains(&c.group) {
        let narrowed = all
            .iter()
            .any(|x| x.group == c.group && only_matches(x, opts));
        !narrowed || only_matches(c, opts)
    } else {
        only_matches(c, opts)
    }
}

/// Runs the gate; returns whether it passed (no DIFF, no FAIL).
/// Runs the selected cases (in parallel) without printing or writing the
/// report.
pub fn run_outcomes(repo: &Path, opts: &Options) -> Result<Vec<Outcome>, String> {
    let cache = cache_dir()?;
    let all = discover(repo)?;
    let cases: Vec<Case> = all
        .iter()
        .filter(|c| selected(c, &all, opts))
        .filter(|c| {
            if !opts.analyses.is_empty() {
                return c.compile_error.is_none();
            }
            // Phase 4 stress inputs have no pinned Phase 2 baseline. They
            // remain available to the visual gate via --only or --group extras.
            c.group != "extras"
                || !matches!(c.name.as_str(), "fib18" | "dp_realloc")
                || only_matches(c, opts)
                || opts.groups.contains(&c.group)
        })
        .cloned()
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
    Ok(outcomes)
}

pub fn run(repo: &Path, opts: &Options) -> Result<bool, String> {
    let cache = cache_dir()?;
    let outcomes = run_outcomes(repo, opts)?;
    let report = report(&outcomes, opts);
    let path = cache.join("gate-report.md");
    std::fs::write(&path, &report).map_err(|e| format!("{}: {e}", path.display()))?;
    if opts.groups.is_empty()
        && opts.only.is_empty()
        && !opts.steps_only
        && opts.analyses.is_empty()
    {
        let counts = cache.join("gate-counts.txt");
        std::fs::write(&counts, count_table(&outcomes))
            .map_err(|e| format!("{}: {e}", counts.display()))?;
    }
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

/// The per-case class-count table that `crates/cli/tests/data/gate-counts.txt`
/// pins (see `crates/cli/tests/improvements.rs`): one line per case, sorted,
/// with the verdict label, the row counts, every step class's row count and
/// every memory class's pair count. A full `cpp-tutor gate` run also writes
/// it to `$HOME/.cache/cpp-tutor/gate-counts.txt`.
pub fn count_table(outcomes: &[Outcome]) -> String {
    let mut lines: Vec<String> = outcomes
        .iter()
        .map(|o| {
            let r = &o.result;
            let steps: Vec<String> = r
                .steps
                .class_counts()
                .iter()
                .map(|(k, n)| format!("{}={n}", k.name()))
                .collect();
            let mem: Vec<String> = r
                .mem_class_counts()
                .iter()
                .map(|(k, n)| format!("{}={n}", k.name()))
                .collect();
            format!(
                "{} {} old={} new={} steps[{}] mem[{}] unclassified={} mem_diffs={} improvements={}",
                o.case.key(),
                r.label(),
                r.old_len,
                r.new_len,
                steps.join(","),
                mem.join(","),
                r.steps.unclassified().count(),
                r.mem_diffs.len(),
                r.improvements.len() + r.steps.improvements.len(),
            )
        })
        .collect();
    lines.sort();
    let mut out = lines.join("\n");
    out.push('\n');
    out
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
    ) + &format!("; memory-classified pairs [{}]", mem_totals(outcomes))
}

/// `V1=3 V2=1 …` over every case.
fn mem_totals(outcomes: &[Outcome]) -> String {
    let mut m: BTreeMap<MemClass, usize> = BTreeMap::new();
    for o in outcomes {
        for (k, n) in o.result.mem_class_counts() {
            *m.entry(k).or_insert(0) += n;
        }
    }
    m.iter()
        .map(|(k, n)| format!("{}={n}", k.name()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn report(outcomes: &[Outcome], opts: &Options) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# cpp-tutor gate report\n");
    if !opts.analyses.is_empty() {
        let _ = writeln!(s, "Mode: analyses ({})\n", analyses::names(&opts.analyses));
        let _ = writeln!(s, "{}\n", summary(outcomes));
        for o in outcomes {
            let _ = writeln!(
                s,
                "- `{}` **{}** {}",
                o.case.key(),
                o.result.label(),
                o.result.note
            );
        }
        return s;
    }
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
    let _ = writeln!(
        s,
        "The Phase 2 baseline is pinned in `crates/cli/tests/data/gate-counts.txt`. \
         Review any change to its per-case counts. The classification rules are in \
         `crates/cli/src/gate.rs`.\n"
    );
    let _ = writeln!(s, "## Per case\n");
    let heads: Vec<&str> = StepClass::ALL.iter().map(|k| k.name()).collect();
    let _ = writeln!(
        s,
        "| case | verdict | old | new | {} | unclassified | interior `???` rows | steps ms |",
        heads.join(" | ")
    );
    let _ = writeln!(
        s,
        "|---|---|---|---|{}---|---|---|",
        "---|".repeat(heads.len())
    );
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
    let _ = writeln!(s, "\n## Every S3, S3b, S4 and S4b row\n");
    for k in [StepClass::S3, StepClass::S3b, StepClass::S4, StepClass::S4b] {
        let rows: Vec<String> = outcomes
            .iter()
            .flat_map(|o| {
                o.result
                    .steps
                    .notes
                    .iter()
                    .filter(move |n| n.class == Some(k))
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
        let _ = writeln!(s, "### {} ({} rows)\n", k.name(), rows.len());
        for r in rows {
            let _ = writeln!(s, "{r}");
        }
        let _ = writeln!(s);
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
    let _ = writeln!(
        s,
        "## Memory classes (every pair)\n\n\
         Rules: `classify_memory` in `crates/cli/src/gate.rs`. S5m and S6m are the \
         S5 and S6 mechanisms seen in memory.\n"
    );
    for k in MemClass::ALL {
        let rows: Vec<String> = outcomes
            .iter()
            .flat_map(|o| {
                o.result
                    .mem_classes
                    .iter()
                    .filter(move |(_, _, c)| c.contains(&k))
                    .map(move |(a, b, c)| {
                        let names: Vec<&str> = c.iter().map(|x| x.name()).collect();
                        format!("- `{}` old {a} new {b} ({})", o.case.key(), names.join("+"))
                    })
            })
            .collect();
        let _ = writeln!(s, "### {} ({} pairs)\n", k.name(), rows.len());
        for r in rows {
            let _ = writeln!(s, "{r}");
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
            let _ = writeln!(s, "- old {:?} new {:?}: {}", n.old, n.new, n.what);
        }
        for (i, p) in r.mem_diffs.iter().take(40) {
            // The engine row aligned with old row `i`.
            let b = r.steps.pairs.iter().find(|x| x.0 == *i).map(|x| x.1);
            let _ = writeln!(
                s,
                "- memory step {i} (new {}): {}",
                b.map_or("-".to_string(), |b| b.to_string()),
                p.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
            );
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

#[cfg(test)]
mod tests {
    use super::{errors_agree as agree, sans_frame_addresses as sans};

    #[test]
    fn only_backtrace_addresses_are_ignored() {
        let msg = |addr: &str, f: &str| format!("signal 6\n   at {addr}: {f} (raise.c:26)");
        assert_eq!(
            sans(&msg("0x4C67468", "raise")),
            sans(&msg("0x4C674A8", "raise"))
        );
        assert_ne!(
            sans(&msg("0x4C67468", "raise")),
            sans(&msg("0x4C67468", "abort"))
        );
        for kept in [
            "Invalid read at 0x10: x",
            " Address 0x4C4: is 0 bytes after",
            "by hand",
        ] {
            assert_eq!(sans(kept), kept);
        }
    }

    /// Only the libraries' own frames may lose their file and line, and only
    /// in the new recording.
    #[test]
    fn only_library_frames_may_lose_their_file_and_line() {
        const LIBC: &str = "(in /usr/lib/aarch64-linux-gnu/libc.so.6)";
        let raise = "by 0x1: raise (raise.c:26)";
        let main = "by 0x1: main (usercode.cpp:22)";

        assert!(agree(raise, &format!("by 0x2: raise {LIBC}")));
        assert!(agree(
            raise,
            "by 0x2: raise (in /lib/ld-linux-aarch64.so.1)"
        ));
        assert!(agree(
            "by 0x1: (below main) (libc_start_call_main.h:58)",
            &format!("by 0x2: (below main) {LIBC}")
        ));

        // Another function, or the program's own frames.
        assert!(!agree(raise, &format!("by 0x2: abort {LIBC}")));
        assert!(!agree(main, "by 0x2: main (in /work/usercode.exe)"));
        assert!(!agree(main, "by 0x2: main (in /usr/lib/x/libc.so.6)"));
        assert!(!agree(
            "by 0x1: main (usercode.c:22)",
            "by 0x2: main (in /usr/lib/x/libc.so.6)"
        ));
        assert!(!agree(main, "by 0x2: main (usercode.cpp:23)"));
        assert!(!agree(raise, "by 0x2: raise (in /work/usercode.exe)"));
        // Never the other way round, and never another line of the library.
        assert!(!agree("by 0x1: raise (in /usr/lib/x/libc.so.6)", raise));
        assert!(!agree(raise, "by 0x2: raise (raise.c:27)"));
        // Only a shared library: the name ends in `.so` or has a version after it.
        assert!(agree(raise, "by 0x2: raise (in /usr/lib/x/libsolver.so)"));
        for other in ["libsolver.a", "foo.sock", "x.so.d/tool", "libc.sound"] {
            let new = format!("by 0x2: raise (in /usr/lib/x/{other})");
            assert!(!agree(raise, &new), "{other}");
        }
        // A function's name may have parentheses of its own.
        let call = "by 0x1: std::function<void (int)>::operator()(int) const";
        assert!(agree(
            &format!("{call} (std_function.h:591)"),
            &format!("{call} {LIBC}")
        ));
        assert!(!agree(
            &format!("{call} (std_function.h:591)"),
            &format!("by 0x1: std::function<void (long)>::operator()(int) const {LIBC}")
        ));
        // Not a backtrace line.
        assert!(!agree("raise (raise.c:26)", &format!("raise {LIBC}")));

        let two = format!("{raise}\n{main}");
        assert!(agree(&two, &two));
        assert!(agree(&two, &format!("by 0x2: raise {LIBC}\n{main}")));
        assert!(!agree(&two, raise));
        assert!(!agree(raise, &two));
        // One line's excuse does not cover another line's change.
        assert!(!agree(
            &two,
            &format!("by 0x2: raise {LIBC}\nby 0x1: main (usercode.cpp:23)")
        ));
    }
}
