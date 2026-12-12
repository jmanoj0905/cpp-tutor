//! Port of `tracer/opt-cpp-backend/step_limits.py`: the passes that run on
//! the deduplicated step list (`drop_entry_duplicates`, `fix_call_frames`,
//! `fix_precall_lines`) and the end-of-trace decision (`apply_step_limits`).

use super::{Event, Label, StepRow, StepSequence};

/// `step_limits.DISPLAY_CAP`.
pub const DISPLAY_CAP: usize = 2000;

/// `step_limits.SPIN_RUN`: minimum identical-fingerprint run at the tail of
/// the raw (pre-dedup) steps that marks a single-line spin.
pub const SPIN_RUN: usize = 8;

/// `step_limits._TOO_LONG_MSG`, verbatim.
pub const TOO_LONG_MSG: &str = "This program runs longer than we can trace. Trace these \
                                steps, then try a smaller input to see the rest.";

/// `step_limits._loop_msg`'s format string, verbatim (`%d` is the line).
pub const LOOP_MSG_TEMPLATE: &str = "This looks like an infinite loop -- the program keeps \
                                     returning to the same state around line %d. Check your \
                                     loop condition.";

/// `step_limits._loop_msg(line)`.
pub fn loop_msg(line: i32) -> String {
    LOOP_MSG_TEMPLATE.replace("%d", &line.to_string())
}

fn top_frame_id(r: &StepRow) -> Option<crate::frames::FrameId> {
    r.frames.last().map(|f| f.frame_id)
}

/// `step_limits.drop_entry_duplicates`: drop GCC 13's spurious step on the
/// callee's opening line just before a `call` (see the Python docstring).
pub fn drop_entry_duplicates<'a>(rows: Vec<StepRow<'a>>) -> Vec<StepRow<'a>> {
    let mut out: Vec<StepRow<'a>> = Vec::with_capacity(rows.len());
    let n = rows.len();
    let mut drop = vec![false; n];
    // Decide with the kept list so far (`out[-1]`), as the Python does.
    let mut last_kept: Option<usize> = None;
    for i in 0..n {
        let p = &rows[i];
        let skip = match (rows.get(i + 1), last_kept) {
            (Some(nxt), Some(k)) => {
                let prev = &rows[k];
                p.event == Event::StepLine
                    && nxt.event == Event::Call
                    && nxt.line == p.line
                    && top_frame_id(nxt) != top_frame_id(p)
                    && top_frame_id(prev) == top_frame_id(p)
                    && prev.line != p.line
            }
            _ => false,
        };
        if skip {
            drop[i] = true;
        } else {
            last_kept = Some(i);
        }
    }
    for (i, r) in rows.into_iter().enumerate() {
        if !drop[i] {
            out.push(r);
        }
    }
    out
}

/// `step_limits.fix_call_frames`: at a `call`, the pushed frame becomes the
/// next step's top frame when the next step has the same depth. The frame is
/// then decoded from the next step (`frame_source`); `__return__` is not
/// copied, since it lives on the next row's `ret_value`, not on the frame.
pub fn fix_call_frames(rows: &mut [StepRow]) {
    // Forward, in place: row i is changed only after row i - 1 read it, and
    // the "next" row i + 1 is still the original when row i reads it.
    for i in 0..rows.len() {
        if rows[i].event != Event::Call || i + 1 >= rows.len() {
            continue;
        }
        let depth = rows[i].frames.len();
        if depth == 0 || rows[i + 1].frames.len() != depth {
            continue;
        }
        let callee = rows[i + 1].frames[depth - 1];
        let source = rows[i + 1].frame_source[depth - 1];
        rows[i].frames[depth - 1] = callee;
        rows[i].frame_source[depth - 1] = source;
    }
}

/// `step_limits.fix_precall_lines`: a `step_line` followed by a `call` on
/// the same line takes its top frame's line when that is positive and
/// differs (amd64's call-site step).
pub fn fix_precall_lines(rows: &mut [StepRow]) {
    for i in 0..rows.len() {
        let Some(nxt) = rows.get(i + 1) else { continue };
        if rows[i].event != Event::StepLine || nxt.event != Event::Call {
            continue;
        }
        if nxt.line != rows[i].line {
            continue;
        }
        if let Some(fl) = rows[i].frames.last().map(|f| f.line) {
            if fl > 0 && fl != rows[i].line {
                rows[i].line = fl;
            }
        }
    }
}

/// `step_limits._loop_cut_index`: keep through the second occurrence of the
/// final state, if there was a distinct state between the two sightings.
/// Fingerprints lazily: the last row, then rows from the start until the
/// second sighting (the same answer as over every row's fingerprint).
fn loop_cut_index(
    rows: &[StepRow],
    fingerprint: &mut impl FnMut(&StepRow) -> u64,
) -> Option<usize> {
    let n = rows.len();
    if n < 2 {
        return None;
    }
    let last_row = &rows[n - 1];
    let last = fingerprint(last_row);
    let mut first = None;
    // Whether a distinct state was seen since the first sighting.
    let mut body = false;
    for (i, row) in rows.iter().enumerate() {
        // A row whose line, frames or return value differ from the last
        // row's has a different fingerprint (they are hashed into it), so
        // its memory need not be decoded to tell.
        let differs = if i == n - 1 {
            false
        } else {
            !same_shape(row, last_row) || fingerprint(row) != last
        };
        if differs {
            body |= first.is_some();
            continue;
        }
        if first.is_none() {
            first = Some(i);
            continue;
        }
        return body.then_some(i + 1);
    }
    None
}

/// Whether two rows agree on everything [`super::fingerprint`] hashes
/// besides the memory state.
fn same_shape(a: &StepRow, b: &StepRow) -> bool {
    a.line == b.line
        && a.ret_value == b.ret_value
        && a.frames.len() == b.frames.len()
        && a.frames
            .iter()
            .zip(&b.frames)
            .all(|(x, y)| x.frame_id == y.frame_id)
}

/// `step_limits.apply_step_limits`. The label replaces the last row's event
/// and message on output ([`StepSequence::event_name`]).
pub fn apply_step_limits<'a>(
    mut rows: Vec<StepRow<'a>>,
    mut fingerprint: impl FnMut(&StepRow) -> u64,
    max_steps_exceeded: bool,
    spin_at_cap: bool,
    display_cap: usize,
) -> StepSequence<'a> {
    if rows.is_empty() {
        return StepSequence { rows, label: None };
    }
    if max_steps_exceeded {
        rows.truncate(display_cap);
        if spin_at_cap {
            let line = rows[rows.len() - 1].line;
            return StepSequence {
                rows,
                label: Some(Label::InfiniteLoop { line }),
            };
        }
        if let Some(cut) = loop_cut_index(&rows, &mut fingerprint) {
            rows.truncate(cut);
            let line = rows[cut - 1].line;
            return StepSequence {
                rows,
                label: Some(Label::InfiniteLoop { line }),
            };
        }
        return StepSequence {
            rows,
            label: Some(Label::TooLong),
        };
    }
    let label = if rows.len() > display_cap {
        rows.truncate(display_cap);
        Some(Label::TooLong)
    } else {
        None
    };
    StepSequence { rows, label }
}
