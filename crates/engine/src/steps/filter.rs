//! Port of the filtering in `tracer/opt-cpp-backend/vg_to_opt_trace.py`'s
//! `__main__` block, plus `attach_return_values`. Each pass is one function
//! and runs in the Python's order; see [`super::build_steps_with`].
//!
//! The Python marks points `to_delete` in several passes and removes them
//! all at once; [`Work`] carries that flag.

use super::{Event, StepRow, SPIN_RUN};
use crate::frames::{FrameId, UNKNOWN};

pub(crate) struct Work<'a> {
    pub row: StepRow<'a>,
    /// The raw step's return register (`ret_reg`).
    pub ret_reg: u64,
    /// The raw step returned. A point after it with the same frames is
    /// another call, made by code that isn't recorded.
    pub returned: bool,
    pub to_delete: bool,
}

fn ids_eq(a: &StepRow, b: &StepRow) -> bool {
    a.frames.len() == b.frames.len()
        && a.frames
            .iter()
            .zip(&b.frames)
            .all(|(x, y)| x.frame_id == y.frame_id)
}

/// `a`'s frame ids equal `b`'s minus its last one.
fn ids_prefix(a: &StepRow, b: &StepRow) -> bool {
    a.frames.len() + 1 == b.frames.len()
        && a.frames
            .iter()
            .zip(&b.frames)
            .all(|(x, y)| x.frame_id == y.frame_id)
}

/// Pass 1 (vg_to_opt_trace.py:420-443): drop points with a `0x0_` frame id,
/// and points whose *innermost* frame is `???`.
///
/// The Python drops a point if any frame is `???`. Valgrind named libc
/// frames from libc's symbols (`qsort_r`, `msort_with_tmp.part.0`), so a
/// user comparator under `qsort` kept its steps there; the engine names
/// every frame outside the executable `???`. Dropping on an interior `???`
/// would lose those steps, so only an unnamed innermost frame (never user
/// code) counts as bogus. A point with no frames at all is dropped too (the
/// Python asserts there is at least `main`).
pub(crate) fn drop_bogus(rows: Vec<StepRow>) -> Vec<StepRow> {
    rows.into_iter()
        .filter(|r| {
            !r.frames.is_empty()
                && !r.frames.iter().any(|f| f.frame_id.fp == 0)
                && r.frames.last().map(|f| f.name) != Some(UNKNOWN)
        })
        .collect()
}

/// Pass 2 (vg_to_opt_trace.py:446-484): keep the first point, then each
/// point whose frame ids equal the *previous filtered point's* (not the
/// previous kept one's), or differ by one push or one pop at the end.
pub(crate) fn continuity(rows: Vec<StepRow>) -> Vec<StepRow> {
    let mut keep = vec![false; rows.len()];
    if let Some(k) = keep.first_mut() {
        *k = true;
    }
    for i in 1..rows.len() {
        let (prev, cur) = (&rows[i - 1], &rows[i]);
        keep[i] = ids_eq(prev, cur) || ids_prefix(prev, cur) || ids_prefix(cur, prev);
    }
    rows.into_iter()
        .zip(keep)
        .filter_map(|(r, k)| k.then_some(r))
        .collect()
}

/// Pass 3 (vg_to_opt_trace.py:486-525): label `call` (one push) and `return`
/// (on the point *before* one pop). On any deeper step (as the Python, even
/// one that is not a clean push), mark the following consecutive points with
/// the same frame ids and line `to_delete`.
pub(crate) fn classify(w: &mut [Work]) {
    for cur in 1..w.len() {
        let prev = cur - 1;
        let (pl, cl) = (w[prev].row.frames.len(), w[cur].row.frames.len());
        if pl < cl {
            if ids_prefix(&w[prev].row, &w[cur].row) {
                w[cur].row.event = Event::Call;
            }
            for f in cur + 1..w.len() {
                if ids_eq(&w[cur].row, &w[f].row)
                    && w[cur].row.line == w[f].row.line
                    && !w[f - 1].returned
                {
                    w[f].to_delete = true;
                } else {
                    break;
                }
            }
        } else if pl > cl && ids_prefix(&w[cur].row, &w[prev].row) {
            w[prev].row.event = Event::Return;
        }
    }
}

/// Pass 4 (vg_to_opt_trace.py:527-535): when the run did not stop on an
/// error, the last point becomes an `exception` carrying the end-of-trace
/// message if there is one, else a faux `return` from `main`.
pub(crate) fn faux_final(w: &mut [Work], success: bool, end_error: Option<&str>) {
    let Some(last) = w.last_mut() else { return };
    if !success {
        return;
    }
    match end_error {
        Some(msg) => {
            last.row.event = Event::Exception;
            last.row.error = Some(msg.to_string());
        }
        None => last.row.event = Event::Return,
    }
}

/// vg_to_opt_trace.py:553-559: a `return` is never deleted by the call
/// lookahead (a one-liner's call and return share a line).
pub(crate) fn keep_returns(w: &mut [Work]) {
    for x in w.iter_mut() {
        if x.row.event == Event::Return {
            x.to_delete = false;
        }
    }
}

/// Pass 5 (vg_to_opt_trace.py:562-592): with the step budget exhausted, a
/// tail run of at least [`SPIN_RUN`] identical fingerprints (skipping
/// `to_delete` points and `return`s) is a single-line spin.
pub(crate) fn spin_at_cap(
    w: &[Work],
    max_steps_exceeded: bool,
    fingerprint: &mut impl FnMut(&StepRow) -> u64,
) -> bool {
    if !max_steps_exceeded {
        return false;
    }
    let mut run = 0;
    let mut tail = None;
    for x in w.iter().rev() {
        if x.to_delete || x.row.event == Event::Return {
            continue;
        }
        let fp = fingerprint(&x.row);
        let t = *tail.get_or_insert(fp);
        if fp != t {
            break;
        }
        run += 1;
        if run >= SPIN_RUN {
            break;
        }
    }
    run >= SPIN_RUN
}

/// Pass 6 (vg_to_opt_trace.py:594-620, `ONLY_ONE_REC_PER_LINE`): drop a
/// `step_line` that repeats the previous point's line and frame ids when
/// that one was a `step_line` too and the call is still the same. "Previous" is the previous point in the
/// list, kept or not.
pub(crate) fn first_per_line(w: Vec<Work>) -> Vec<Work> {
    let mut skip = vec![false; w.len()];
    for i in 1..w.len() {
        let (p, c) = (&w[i - 1].row, &w[i].row);
        skip[i] = !p.frames.is_empty()
            && c.event == Event::StepLine
            && p.event == Event::StepLine
            && c.line == p.line
            && !w[i - 1].returned
            && ids_eq(p, c);
    }
    w.into_iter()
        .zip(skip)
        .filter_map(|(x, s)| (!s).then_some(x))
        .collect()
}

/// Pass 7 (vg_to_opt_trace.py:622-647): after a `return`, delete the
/// caller's step back on its call-site line, unless the step after it is
/// in a different function.
pub(crate) fn same_line_return(w: &mut [Work]) {
    for i in 1..w.len().saturating_sub(1) {
        let (prev, cur, next) = (&w[i - 1].row, &w[i].row, &w[i + 1].row);
        if prev.event != Event::Return || prev.frames.len() <= 1 {
            continue;
        }
        let caller = prev.frames[prev.frames.len() - 2];
        let top = cur.frames[cur.frames.len() - 1];
        let cur_name = top.name;
        let next_name = next.frames.last().map(|f| f.name);
        if top.frame_id == caller.frame_id && top.line == caller.line && Some(cur_name) == next_name
        {
            w[i].to_delete = true;
        }
    }
}

/// Pass 8 (vg_to_opt_trace.py:650-656): delete every point before the
/// first one whose innermost function is `main`.
pub(crate) fn before_main(w: &mut [Work]) {
    for x in w.iter_mut() {
        if x.row.frames.last().map(|f| f.name) == Some("main") {
            break;
        }
        x.to_delete = true;
    }
}

// ---- attach_return_values (vg_to_opt_trace.py:356-397) ----

/// Python's `str.isspace` (`\s`/`strip()` for str patterns): Unicode
/// White_Space plus the C0 separators U+001C..U+001F.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// A `\w` character for Python's `\b` on str patterns.
fn py_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `RETURN_EXPR_RE.search(line)` with `m.group(1).strip()` non-empty, for
/// `RETURN_EXPR_RE = re.compile(r'\breturn\b\s*([^;]*);')`.
///
/// `search` reports only the leftmost match. A match starts at a
/// word-bounded `return` and needs a `;` somewhere after it; `\s*` then
/// `[^;]*` cover exactly the text up to the first `;`, so `group(1).strip()`
/// is that text stripped. If the leftmost word-bounded `return` has no `;`
/// after it, no later one has either. So: take the first word-bounded
/// `return`, and test the text between it and the next `;`.
pub fn returns_expr(line: &str) -> bool {
    let mut from = 0;
    while let Some(off) = line[from..].find("return") {
        let at = from + off;
        let end = at + "return".len();
        let before_ok = line[..at].chars().next_back().is_none_or(|c| !py_word(c));
        let after_ok = line[end..].chars().next().is_none_or(|c| !py_word(c));
        if before_ok && after_ok {
            return match line[end..].find(';') {
                Some(semi) => !line[end..end + semi].chars().all(py_space),
                None => false,
            };
        }
        from = at + 1;
    }
    false
}

/// `to_signed32`.
pub fn to_signed32(u: u64) -> i32 {
    (u & 0xFFFF_FFFF) as u32 as i32
}

fn frame_returns_scalar(lines_visited: &[i32], source_lines: &[&str]) -> bool {
    lines_visited.iter().any(|&ln| {
        ln >= 1
            && (ln as usize) <= source_lines.len()
            && returns_expr(source_lines[ln as usize - 1])
    })
}

/// `attach_return_values`: on every `return` point, if its innermost frame
/// ran a line with `return <expr>;` during this invocation (the run of
/// immediately preceding points at the same depth and top frame id, this
/// point included), its return value is the return register as an `int`.
/// Runs on the undeduplicated list, `to_delete` points included.
pub(crate) fn attach_return_values(w: &mut [Work], source: &str) {
    let source_lines: Vec<&str> = source.split('\n').collect();
    let mut lines: Vec<i32> = Vec::new();
    for i in 0..w.len() {
        if w[i].row.event != Event::Return || w[i].row.frames.is_empty() {
            continue;
        }
        let depth = w[i].row.frames.len();
        let callee: FrameId = w[i].row.frames[depth - 1].frame_id;
        lines.clear();
        for x in w[..=i].iter().rev() {
            let fs = &x.row.frames;
            if fs.len() != depth || fs[depth - 1].frame_id != callee {
                break;
            }
            lines.push(x.row.line);
        }
        if frame_returns_scalar(&lines, &source_lines) {
            w[i].row.ret_value = Some(to_signed32(w[i].ret_reg));
        }
    }
}
