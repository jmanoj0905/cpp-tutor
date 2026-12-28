//! The step sequence: which raw steps the learner sees, with which event,
//! frames, return values and end-of-trace label. A port of the filtering in
//! `tracer/opt-cpp-backend/vg_to_opt_trace.py` and of `step_limits.py`.
//!
//! # Passes, in the Python's order
//!
//! 1. drop bogus points (`0x0_` frame ids, an unnamed innermost frame;
//!    see [`filter::drop_bogus`] for the `???` ruling)
//! 2. frame-id continuity filter
//! 3. call/return classification and the same-line call lookahead
//! 4. faux final return (or the end-of-trace error)
//! 5. `attach_return_values` — the Python runs it here, on the
//!    undeduplicated points, because it needs each frame's full line history
//! 6. raw-tail spin detection ([`SPIN_RUN`])
//! 7. first record per (line, frames) run
//! 8. same-line return skip
//! 9. pre-`main` removal
//! 10. [`drop_entry_duplicates`]
//! 11. [`fix_call_frames`]
//! 12. [`fix_precall_lines`]
//! 13. [`apply_step_limits`]
//!
//! # Raw steps to points
//!
//! Each raw step is one old record: its stdout is everything written before
//! it ([`Trace::stdout_at`]), and its error is the first ERROR between it and
//! the next step (`events(raw + 1)`; a crash's trailing ERROR belongs to the
//! last step), because Valgrind printed an instruction's error after that
//! instruction's record. The first step with an error ends the list, as the
//! Python stopped parsing there. An ERROR before the first step made the
//! Python's first record unparsable, which left no points at all; that is
//! kept.

mod braces;
mod filter;
mod limits;
pub(crate) mod stream;

pub use filter::{returns_expr, to_signed32};
pub use limits::{
    apply_step_limits, drop_entry_duplicates, fix_call_frames, fix_precall_lines, loop_msg,
    DISPLAY_CAP, LOOP_MSG_TEMPLATE, SPIN_RUN, TOO_LONG_MSG,
};

use crate::decode::Inputs;
use crate::dwarf::{DwarfModel, FuncId};
use crate::frames::{frame_keys_at, CallSites, Frame, FrameId, Progress, Symbols};

use crate::store::{self, Trace};
use filter::Work;
use smallvec::SmallVec;

/// `vg_to_opt_trace.py`'s suffix on a Memcheck error's exception message.
pub const ERROR_SUFFIX: &str = "\n(Stopped running after the first error. Please fix your code.)";

/// A point's event before the end-of-trace label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    StepLine,
    Call,
    Return,
    Exception,
}

impl Event {
    /// The OPT event name.
    pub fn name(self) -> &'static str {
        match self {
            Event::StepLine => "step_line",
            Event::Call => "call",
            Event::Return => "return",
            Event::Exception => "exception",
        }
    }
}

/// The indexed call site for resolving a caller independently of depth.
/// Its frame pointer is already in FrameId.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameLocation {
    pub pc: u64,
    pub sp: u64,
    pub cfa: Option<u64>,
    pub progress: Progress,
}

/// What identifies a frame to the step rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameKey<'a> {
    pub location: FrameLocation,
    pub func: Option<FuncId>,
    /// The frame's function name (`???` outside the executable).
    pub name: &'a str,
    /// Displays as `0x{fp:X}_{depth}`.
    pub frame_id: FrameId,
    /// The step's line for the innermost frame, the call site's otherwise.
    pub line: i32,
}

impl<'a> From<&Frame<'a>> for FrameKey<'a> {
    fn from(f: &Frame<'a>) -> Self {
        FrameKey {
            location: FrameLocation {
                pc: f.pc,
                sp: f.sp,
                cfa: f.cfa,
                progress: f.progress,
            },
            func: f.func,
            name: f.name,
            frame_id: f.frame_id,
            line: f.line,
        }
    }
}

/// One visible step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRow<'a> {
    /// The raw step this row is.
    pub raw: u32,
    pub line: i32,
    pub event: Event,
    /// Outermost (`main`) first.
    pub frames: SmallVec<[FrameKey<'a>; 16]>,
    /// The raw step each frame's variables are decoded from: `raw`, except
    /// for a `call` row's callee, which [`fix_call_frames`] takes from the
    /// next row.
    pub frame_source: SmallVec<[u32; 16]>,
    /// The innermost frame's `__return__` (only on `return` rows).
    pub ret_value: Option<i32>,
    /// The full exception message of an `exception` row.
    pub error: Option<String>,
    /// Bytes of stdout visible at this step.
    pub stdout_len: u32,
}

/// A trace at the raised limits ends when more calls than this are open:
/// every step shows, and every analysis reads, all of them.
pub const MAX_OPEN_CALLS: usize = 2_500;

/// How the trace ends, when the step limits cut or label it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    /// `instruction_limit_reached`.
    TooLong,
    Stopped,
    /// More calls were open at once than a step can show.
    TooDeep,
    /// `infinite_loop_detected`.
    InfiniteLoop {
        line: i32,
    },
}

impl Label {
    pub fn event_name(self) -> &'static str {
        match self {
            Label::TooLong | Label::Stopped | Label::TooDeep => "instruction_limit_reached",
            Label::InfiniteLoop { .. } => "infinite_loop_detected",
        }
    }

    pub fn message(self) -> String {
        match self {
            Label::TooLong => TOO_LONG_MSG.to_string(),
            Label::Stopped => "Stopped by you. Trace the steps recorded so far.".into(),
            Label::TooDeep => format!(
                "{MAX_OPEN_CALLS} calls are open at once here, the most we can trace. If you did \
                 not expect that, a recursive call may never reach its base case."
            ),
            Label::InfiniteLoop { line } => loop_msg(line),
        }
    }

    /// [`Self::message`] in the product's own words, which also fit a
    /// program that is only long, or only stuck.
    pub fn plain(self) -> String {
        match self {
            Label::TooLong => "The recording stops here: these are all the steps that fit in \
                               one. The program itself may go on. If you did not expect so \
                               many, look for a loop that never ends."
                .into(),
            Label::Stopped => {
                "You stopped the recording here. The program would have gone on.".into()
            }
            Label::TooDeep => format!(
                "The recording stops here: {MAX_OPEN_CALLS} calls are open at once. If you did \
                 not expect that, a call may never reach its base case."
            ),
            Label::InfiniteLoop { line } => format!(
                "The recording stops here: this looks like an endless loop. Around line {line} \
                 the program keeps coming back to the same state."
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepSequence<'a> {
    pub rows: Vec<StepRow<'a>>,
    /// Replaces the last row's event and exception message on output.
    pub label: Option<Label>,
}

impl StepSequence<'_> {
    /// Row `i`'s output event name, the label's on the last row.
    pub fn event_name(&self, i: usize) -> &'static str {
        match self.label {
            Some(l) if i + 1 == self.rows.len() => l.event_name(),
            _ => self.rows[i].event.name(),
        }
    }

    /// Row `i`'s output `exception_msg`, the label's on the last row.
    pub fn exception_msg(&self, i: usize) -> Option<String> {
        match self.label {
            Some(l) if i + 1 == self.rows.len() => Some(l.message()),
            _ => self.rows[i].error.clone(),
        }
    }
}

/// `step_limits.fingerprint`, given `state`: a hash of every frame's
/// decoded locals, the globals and the heap. Adds the line, the frame ids
/// and `__return__`; leaves out stdout and the event, as the Python does.
pub fn fingerprint(row: &StepRow, state: u64) -> u64 {
    // FNV-1a over u64 words: deterministic across runs and builds.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        for b in v.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(row.line as i64 as u64);
    mix(row.frames.len() as u64);
    for f in &row.frames {
        mix(f.frame_id.fp);
        mix(f.frame_id.depth as u64);
    }
    match row.ret_value {
        Some(v) => {
            mix(1);
            mix(v as i64 as u64);
        }
        None => mix(0),
    }
    mix(state);
    h
}

/// The Python's old-format ERROR line for an ERROR record (patch 0006
/// appended ` @ 0x<addr>` to invalid read/write, invalid free and
/// mismatched free), plus [`ERROR_SUFFIX`].
fn error_message(kind: u8, addr: u64, message: &[u8]) -> String {
    let mut s = String::from("ERROR: ");
    s.push_str(&String::from_utf8_lossy(message));
    if matches!(kind, 1 | 2 | 3 | 5) {
        s.push_str(&format!(" @ 0x{addr:x}"));
    }
    // the Python read the line with strip()
    let n = s.trim_end().len();
    s.truncate(n);
    s.push_str(ERROR_SUFFIX);
    s
}

pub(crate) fn first_error(events: &[store::Event]) -> Option<String> {
    events.iter().find_map(|e| match *e {
        store::Event::Error {
            kind,
            addr,
            message,
            ..
        } => Some(error_message(kind, addr, message)),
        _ => None,
    })
}

/// [`build_steps_with`] without an end-of-trace error message.
pub fn build_steps<'a>(
    trace: &Trace,
    frames: impl FnMut(usize) -> SmallVec<[Frame<'a>; 16]>,
    fingerprint: impl FnMut(&StepRow) -> u64,
    source: &str,
) -> StepSequence<'a> {
    build_steps_with(trace, frames, fingerprint, source, None, DISPLAY_CAP)
}

/// Whether the log was cut before the program ended: a partial last record
/// ([`Trace::truncated`]), or no `END` and no `MAX_STEPS` (a watchdog kill
/// that happened to land on a record boundary). Either way the run is
/// labelled as the old `--trace-truncated` path labelled it: too long.
pub fn log_cut(trace: &Trace) -> bool {
    trace.truncated() || (trace.exit_code().is_none() && !trace.max_steps_exceeded())
}

/// The visible steps of `trace`. `frames(raw)` gives a raw step's frames,
/// and is called once per raw step, in order. `fingerprint` hashes a row's
/// observable state (see [`fingerprint`]). `source` is the user's file.
/// `end_error` is `--end-of-trace-error-msg` (Valgrind's "Process
/// terminating" text, see `cpp_tutor_cli::record::end_of_trace_error`),
/// shown on the last step as an `exception` when no Memcheck error ended
/// the run first. It is ignored when the run exited with status 0 (the old
/// pipeline read it only from a Valgrind that exited non-zero).
pub fn build_steps_with<'a>(
    trace: &Trace,
    mut frames: impl FnMut(usize) -> SmallVec<[Frame<'a>; 16]>,
    fingerprint: impl FnMut(&StepRow) -> u64,
    source: &str,
    end_error: Option<&str>,
    display_cap: usize,
) -> StepSequence<'a> {
    build_from_keys(
        trace,
        |i| frames(i).iter().map(FrameKey::from).collect(),
        fingerprint,
        source,
        end_error,
        display_cap,
    )
}

fn build_from_keys<'a>(
    trace: &Trace,
    mut frames: impl FnMut(usize) -> SmallVec<[FrameKey<'a>; 16]>,
    mut fingerprint: impl FnMut(&StepRow) -> u64,
    source: &str,
    end_error: Option<&str>,
    display_cap: usize,
) -> StepSequence<'a> {
    let cut = log_cut(trace);
    let max_steps_exceeded = trace.max_steps_exceeded() || cut;
    // A cut log's last record was partial: the Python failed to parse it and
    // skipped the faux return. A cut on a record boundary is treated the
    // same: its last step is not where the program ended.
    let mut success = !cut;
    let end_error = end_error.filter(|_| trace.exit_code() != Some(0));

    let mut raw: Vec<StepRow<'a>> = Vec::new();
    if first_error(trace.events(0)).is_some() {
        return StepSequence {
            rows: raw,
            label: None,
        };
    }
    for r in 0..trace.len() {
        let fs = frames(r);
        let error = first_error(trace.events(r + 1));
        let exc = error.is_some();
        raw.push(StepRow {
            raw: r as u32,
            line: trace.step(r).line,
            event: if exc {
                Event::Exception
            } else {
                Event::StepLine
            },
            frame_source: fs.iter().map(|_| r as u32).collect(),
            frames: fs,
            ret_value: None,
            error,
            stdout_len: trace.stdout_len_at(r) as u32,
        });
        if exc {
            success = false;
            break;
        }
    }

    let rows = filter::continuity(filter::drop_bogus(raw));
    let mut w: Vec<Work<'a>> = rows
        .into_iter()
        .map(|row| Work {
            ret_reg: trace.step(row.raw as usize).ret_reg,
            returned: trace.step(row.raw as usize).flags & tracelog::format::FLAG_RET != 0,
            row,
            to_delete: false,
        })
        .collect();
    filter::classify(&mut w);
    filter::faux_final(&mut w, success, end_error);
    filter::attach_return_values(&mut w, source);
    filter::keep_returns(&mut w);
    let spin = filter::spin_at_cap(&w, max_steps_exceeded, &mut fingerprint);
    let mut w = filter::first_per_line(w);
    filter::same_line_return(&mut w);
    filter::before_main(&mut w);
    let rows: Vec<StepRow<'a>> = w
        .into_iter()
        .filter(|x| !x.to_delete)
        .map(|x| x.row)
        .collect();

    let mut rows = drop_entry_duplicates(rows);
    fix_call_frames(&mut rows);
    fix_precall_lines(&mut rows);
    apply_step_limits(rows, fingerprint, max_steps_exceeded, spin, display_cap)
}

/// The visible steps of a recording with the visual model as each row's
/// state: [`build_steps_with`] fingerprinting a row by [`hash_memory`] of
/// its decoded model (equal exactly when the models' JSON is equal). Rows
/// are fingerprinted only where the step limits need them (at `MAX_STEPS`).
/// At most `display_cap` rows are kept ([`DISPLAY_CAP`] in every gate).
/// `end_error` is the run's "Process terminating" text, if Valgrind printed
/// one (see [`build_steps_with`]); a crash with no Memcheck error ends on
/// it, as an `exception`, instead of a faux `return`.
pub fn build_model_steps<'a>(
    inp: Inputs<'a, '_>,
    source: &str,
    end_error: Option<&str>,
    display_cap: usize,
) -> StepSequence<'a> {
    let mut limits = if display_cap == DISPLAY_CAP {
        runner::Limits::legacy()
    } else {
        runner::Limits::raised()
    };
    limits.display_cap = display_cap as u32;
    let (rows, label) = stream::collect(inp, source, end_error, limits, false);
    // The CLI's borrowed API must outlive the temporary owned rows.
    let names: crate::fxhash::FxHashSet<_> =
        inp.syms.names().chain([crate::frames::UNKNOWN]).collect();
    let rows = rows
        .iter()
        .map(|r| r.with_names(|n| *names.get(n).unwrap()))
        .collect();
    StepSequence { rows, label }
}

/// [`build_steps`] over a recorded trace: one [`CallSites`] table, then
/// [`frame_keys_at`] once per raw step, in order.
pub fn build_steps_for_trace<'a>(
    trace: &Trace,
    model: &'a DwarfModel,
    syms: &'a Symbols,
    source: &str,
    fingerprint: impl FnMut(&StepRow) -> u64,
) -> StepSequence<'a> {
    let sites = CallSites::build(trace, syms);
    let mut replay = trace.forward();
    build_from_keys(
        trace,
        |i| {
            frame_keys_at(
                trace,
                model,
                syms,
                &sites,
                i,
                replay.advance(trace).unwrap(),
            )
        },
        fingerprint,
        source,
        None,
        DISPLAY_CAP,
    )
}

#[cfg(test)]
mod stream_tests;
