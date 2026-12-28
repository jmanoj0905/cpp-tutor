//! Each stage retains a row only if the next input to that stage can
//! change it. Arbitrarily many raw points can disappear between stages.
use super::{
    first_error, log_cut, returns_expr, to_signed32, Event, FrameKey, Label, MAX_OPEN_CALLS,
    SPIN_RUN,
};
use crate::blocks::Blocks;
use crate::decode::{Inputs, StepDecoder};
use crate::frames::{FrameId, FrameWalk, UNKNOWN};
use crate::fxhash::FxHashSet;
use crate::model::{hash_memory, CellArena};
use crate::session::{FrameSources, FrameStack, SessionFrameKey, SessionRow};
use crate::Trace;
use runner::Limits;
use std::{collections::VecDeque, sync::Arc};
use tracelog::format::FLAG_RET;

pub(crate) struct RawPoint<'a> {
    raw: u32,
    line: i32,
    reg: u64,
    returned: bool,
    stdout_len: u32,
    error: Option<String>,
    frames: &'a [FrameKey<'a>],
    /// This many outermost frames are the previous point's.
    same: usize,
}
impl<'a> RawPoint<'a> {
    /// The following bucket must be closed, or already contain an error.
    pub fn new(t: &Trace, i: usize, (frames, same): (&'a [FrameKey<'a>], usize)) -> Self {
        let step = t.step(i);
        Self {
            raw: i as u32,
            line: frames.last().map_or(step.line, |f| f.line),
            reg: step.ret_reg,
            returned: step.flags & FLAG_RET != 0,
            stdout_len: t.stdout_len_at(i) as u32,
            error: first_error(t.events(i + 1)),
            frames,
            same,
        }
    }
}
pub(crate) struct EndFacts<'a> {
    cut: bool,
    max: bool,
    stopped: bool,
    error: Option<&'a str>,
}
impl<'a> EndFacts<'a> {
    pub fn new(t: &Trace, error: Option<&'a str>, stopped: bool) -> Self {
        Self {
            cut: log_cut(t),
            max: t.max_steps_exceeded(),
            stopped,
            error: error.filter(|_| t.exit_code() != Some(0)),
        }
    }
}

struct Pending {
    row: SessionRow,
    reg: u64,
    /// A point after this one with the same frames is another call, made by
    /// code that isn't recorded.
    returned: bool,
    deleted: bool,
    same_line: bool,
    scalar: bool,
}

#[derive(Default)]
pub(crate) struct StepBuilder {
    limits: Limits,
    returns: Vec<bool>,
    /// The lines on which a function ends (from 0); none where the steps
    /// are the site's.
    ends: Vec<bool>,
    names: FxHashSet<Arc<str>>,
    previous_ids: Vec<FrameId>,
    /// `pending` holds the previous point's frames.
    follows: bool,
    pending: Option<Pending>,
    suppress: bool,
    previous_event: Option<Event>,
    caller: Option<(FrameId, i32)>,
    after_return: Option<Pending>,
    in_main: bool,
    entry: Option<SessionRow>,
    last_kept: Option<(FrameId, i32)>,
    repair: Option<SessionRow>,
    /// A step on the last brace of its function, until the next one shows
    /// that the function ends there.
    brace: Option<SessionRow>,
    tail: VecDeque<SessionRow>,
    pub rows: Blocks<SessionRow>,
    error: bool,
    overflow: bool,
    too_deep: bool,
}

impl StepBuilder {
    pub fn new(source: &str, limits: Limits) -> Self {
        Self {
            limits,
            returns: source.split('\n').map(returns_expr).collect(),
            ends: if limits == Limits::legacy() {
                Vec::new()
            } else {
                super::braces::function_ends(source)
            },
            ..Self::default()
        }
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }
    pub fn cap_reached(&self) -> bool {
        self.cut_deep() || self.overflow && self.limits != Limits::legacy()
    }
    fn cut_deep(&self) -> bool {
        self.too_deep && self.limits != Limits::legacy()
    }
    pub fn done(&self) -> bool {
        self.error || self.cap_reached()
    }

    pub fn push(&mut self, p: RawPoint<'_>) {
        if self.done() {
            return;
        }
        let known = if std::mem::take(&mut self.follows) {
            p.same
        } else {
            0
        };
        self.too_deep = p.frames.len() > MAX_OPEN_CALLS;
        if self.done() {
            return;
        }
        self.error = p.error.is_some();
        let Some(top) = p.frames.last() else {
            return;
        };
        if top.name == UNKNOWN || p.frames[known..].iter().any(|f| f.frame_id.fp == 0) {
            return;
        }
        let ids = &mut self.previous_ids;
        let continuous = ids.is_empty()
            || (ids.len().abs_diff(p.frames.len()) <= 1
                && ids
                    .iter()
                    .zip(p.frames)
                    .skip(known)
                    .all(|(a, b)| *a == b.frame_id));
        ids.truncate(known);
        ids.extend(p.frames[known..].iter().map(|f| f.frame_id));
        if !continuous {
            return;
        }

        let names = &mut self.names;
        let own = |f: &FrameKey| SessionFrameKey {
            location: f.location,
            func: f.func,
            name: match names.get(f.name) {
                Some(n) => n.clone(),
                None => {
                    let n: Arc<str> = f.name.into();
                    names.insert(n.clone());
                    n
                }
            },
            frame_id: f.frame_id,
            line: f.line,
        };
        let prev = self.pending.take();
        let old = prev.as_ref().map(|x| &x.row.frames);
        let same = old.map_or(0, |old| {
            (known..old.len().min(p.frames.len()))
                .find(|&i| {
                    let (a, b) = (&old[i], &p.frames[i]);
                    a.frame_id != b.frame_id
                        || a.func != b.func
                        || a.location != b.location
                        || a.line != b.line
                        || &*a.name != b.name
                })
                .unwrap_or(old.len().min(p.frames.len()))
        });
        let mut own = own;
        let frames = FrameStack::new(old, same, p.frames.len(), |i| own(&p.frames[i]));
        let mut row = SessionRow {
            raw: p.raw,
            line: p.line,
            event: if self.error {
                Event::Exception
            } else {
                Event::StepLine
            },
            frame_source: FrameSources {
                raw: p.raw,
                top: p.raw,
                depth: frames.len(),
            },
            frames,
            ret_value: None,
            error: p.error,
            stdout_len: p.stdout_len,
        };
        let mut scalar = p.line > 0 && self.returns.get(p.line as usize - 1) == Some(&true);
        let mut same_line = false;
        let mut deleted = false;
        if let Some(mut last) = prev {
            let a = &last.row.frames;
            let b = &row.frames;
            let prefix = (same..a.len().min(b.len())).all(|i| a[i].frame_id == b[i].frame_id);
            same_line = prefix && a.len() == b.len() && last.row.line == row.line && !last.returned;
            if a.len() == b.len() && a.top.frame_id == b.top.frame_id {
                scalar |= last.scalar;
            }
            deleted = self.suppress && same_line;
            self.suppress = deleted || a.len() < b.len();
            if prefix && a.len() + 1 == b.len() {
                row.event = Event::Call;
            }
            if prefix && b.len() + 1 == a.len() {
                last.row.event = Event::Return;
            }
            self.classified(last);
        }
        self.pending = Some(Pending {
            row,
            reg: p.reg,
            returned: p.returned,
            deleted,
            same_line,
            scalar,
        });
        self.follows = true;
    }

    fn classified(&mut self, mut p: Pending) {
        let r = &mut p.row;
        if r.event == Event::Return {
            p.deleted = false;
            r.ret_value = p.scalar.then(|| to_signed32(p.reg));
        } else if !p.deleted {
            if self.tail.len() == SPIN_RUN {
                self.tail.pop_front();
            }
            self.tail.push_back(r.clone());
        }
        let previous = self.previous_event.replace(r.event);
        if p.same_line && r.event == Event::StepLine && previous == Some(Event::StepLine) {
            return;
        }
        if let Some(mut wait) = self.after_return.take() {
            wait.deleted |= wait.row.frames.top.name == r.frames.top.name;
            self.visible(wait);
        }
        let caller = self.caller.take();
        if r.event == Event::Return {
            self.caller = r.frames.caller().map(|f| (f.frame_id, f.line));
        }
        let top = &r.frames.top;
        if caller == Some((top.frame_id, top.line)) {
            self.after_return = Some(p);
        } else {
            self.visible(p);
        }
    }

    fn visible(&mut self, p: Pending) {
        let r = p.row;
        self.in_main |= &*r.frames.top.name == "main";
        if !self.in_main || p.deleted {
            return;
        }
        if let Some(wait) = self.entry.take() {
            let skip = r.event == Event::Call
                && wait.line == r.line
                && wait.frames.top.frame_id != r.frames.top.frame_id;
            if !skip {
                self.kept(wait);
            }
        }
        if r.event == Event::StepLine
            && self
                .last_kept
                .is_some_and(|(id, line)| id == r.frames.top.frame_id && line != r.line)
        {
            self.entry = Some(r);
        } else {
            self.kept(r);
        }
    }

    fn kept(&mut self, r: SessionRow) {
        self.last_kept = Some((r.frames.top.frame_id, r.line));
        if let Some(mut wait) = self.repair.take() {
            if wait.event == Event::Call && wait.frames.len() == r.frames.len() {
                wait.frames.top = r.frames.top.clone();
                wait.frame_source.top = r.raw;
            } else if wait.event == Event::StepLine && r.event == Event::Call && r.line == wait.line
            {
                wait.line = wait.frames.top.line;
            }
            self.emit(wait);
        }
        if r.event == Event::Call
            || (r.event == Event::StepLine && r.frames.top.line > 0 && r.line != r.frames.top.line)
        {
            self.repair = Some(r);
        } else {
            self.emit(r);
        }
    }

    /// GCC gives the clean-up of a list such as `{1, 2, 3}` the line of the
    /// function's last brace, though the function goes on. Such a step is
    /// left out, and so is the return to the line that made the list.
    fn emit(&mut self, r: SessionRow) {
        if let Some(wait) = self.brace.take() {
            let at = |f: &SessionFrameKey, line| {
                f.frame_id == wait.frames.top.frame_id && line != wait.line
            };
            let goes_on = at(&r.frames.top, r.line)
                || r.event == Event::Call && r.frames.caller().is_some_and(|f| at(f, f.line));
            if !goes_on {
                self.store(wait)
            } else if r.event == Event::StepLine && self.rows.len() > 0 {
                let last = &self.rows[self.rows.len() - 1];
                if last.event == Event::StepLine
                    && last.line == r.line
                    && last.frames.top.frame_id == r.frames.top.frame_id
                {
                    return;
                }
            }
        }
        if r.event == Event::StepLine
            && self.ends.get((r.line as usize).wrapping_sub(1)) == Some(&true)
        {
            self.brace = Some(r)
        } else {
            self.store(r)
        }
    }

    fn store(&mut self, r: SessionRow) {
        if self.rows.len() < self.limits.display_cap as usize {
            self.rows.push(r);
        } else {
            self.overflow = true;
        }
    }

    pub fn finish(self, end: EndFacts, inp: Inputs) -> (Blocks<SessionRow>, Option<Label>) {
        let mut decoder = StepDecoder::default();
        let mut arena = CellArena::default();
        self.finish_with(
            end,
            |r| {
                let row = r.borrowed();
                let m = decoder.decode_row(inp, &row, &mut arena);
                let fp = super::fingerprint(&row, hash_memory(&m));
                arena = m.into_arena();
                fp
            },
            visible_difference(inp),
        )
    }

    pub(super) fn finish_with(
        mut self,
        end: EndFacts,
        mut fp: impl FnMut(&SessionRow) -> u64,
        mut different: impl FnMut(&SessionRow, &SessionRow) -> bool,
    ) -> (Blocks<SessionRow>, Option<Label>) {
        if let Some(mut p) = self.pending.take() {
            if !self.error && !end.cut && !end.stopped && !self.cut_deep() {
                if let Some(msg) = end.error {
                    p.row.event = Event::Exception;
                    p.row.error = Some(msg.into());
                    // The step it broke on shows, whatever it repeats.
                    p.deleted &= self.limits == Limits::legacy();
                } else {
                    p.row.event = Event::Return;
                }
            }
            self.classified(p);
        }
        if let Some(p) = self.after_return.take() {
            self.visible(p);
        }
        if let Some(r) = self.entry.take() {
            self.kept(r);
        }
        if let Some(r) = self.repair.take() {
            self.emit(r);
        }
        if let Some(r) = self.brace.take() {
            self.store(r);
        }
        if self.rows.len() == 0 {
            return (self.rows, None);
        }
        if end.stopped {
            return (self.rows, Some(Label::Stopped));
        }
        // The trace ends at the error, however much longer the program ran.
        if self.error && self.limits != Limits::legacy() {
            return (self.rows, None);
        }
        if self.cut_deep() && !self.overflow {
            return (self.rows, Some(Label::TooDeep));
        }
        if self.cap_reached() || !(end.cut || end.max) {
            return (self.rows, self.overflow.then_some(Label::TooLong));
        }
        let n = self.rows.len();
        let last = &self.rows[n - 1];
        if self.tail.len() == SPIN_RUN {
            let mut iter = self.tail.iter().rev().map(&mut fp);
            let target = iter.next().unwrap();
            if iter.all(|v| v == target) {
                let line = last.line;
                return (self.rows, Some(Label::InfiniteLoop { line }));
            }
        }
        let mut target = None;
        let mut first = None;
        for i in 0..n {
            let r = &self.rows[i];
            if i != n - 1
                && (r.line != last.line
                    || r.ret_value != last.ret_value
                    || !r
                        .frames
                        .iter()
                        .map(|f| f.frame_id)
                        .eq(last.frames.iter().map(|f| f.frame_id))
                    || different(r, last)
                    || fp(r) != *target.get_or_insert_with(|| fp(last)))
            {
                continue;
            }
            if let Some(j) = first {
                if i > j + 1 {
                    let line = r.line;
                    self.rows.truncate(i + 1);
                    return (self.rows, Some(Label::InfiniteLoop { line }));
                }
                break;
            }
            first = Some(i);
        }
        (self.rows, Some(Label::TooLong))
    }
}

pub(crate) fn collect(
    inp: Inputs,
    source: &str,
    error: Option<&str>,
    limits: Limits,
    stopped: bool,
) -> (Blocks<SessionRow>, Option<Label>) {
    let mut builder = StepBuilder::new(source, limits);
    let t = inp.trace;
    let mut replay = t.forward();
    let mut walk = FrameWalk::default();
    if first_error(t.events(0)).is_none() {
        for i in 0..t.len() {
            let frames = walk.at(
                t,
                inp.model,
                inp.syms,
                inp.sites,
                i,
                replay.advance(t).unwrap(),
            );
            builder.push(RawPoint::new(t, i, frames));
            if builder.done() {
                break;
            }
        }
    }
    builder.finish(EndFacts::new(t, error, stopped), inp)
}

// decode_frame emits the first located variable first, before any duplicate
// name or return handling. Its fully defined signed int is exact in JSON.
// A matching sample proves nothing: those rows still use the full hash.
fn first_int<'a>(
    inp: Inputs<'a, '_>,
    row: &SessionRow,
    mem: &crate::MemoryView,
) -> Option<(&'a crate::dwarf::Var, i32)> {
    let raw = row.frame_source.top as usize;
    let key = &row.frames.top;
    let f = crate::frames::innermost_at(
        inp.trace,
        inp.model,
        inp.syms,
        inp.sites,
        raw,
        mem,
        key.frame_id.depth,
    )?;
    if f.frame_id != key.frame_id || f.func != key.func {
        return None;
    }
    let v = f.vars.iter().find(|v| v.addr.is_some())?;
    let addr = v.addr?;
    if addr < crate::decode::stack_floor(inp.trace, raw, false)
        || !matches!(
            inp.model.ty(v.var.ty),
            crate::dwarf::Type::Base {
                size: 4,
                enc: 5,
                ..
            }
        )
    {
        return None;
    }
    let mut bytes = [0; 4];
    (mem.read(addr, &mut bytes) == crate::Access::Ok).then(|| (v.var, i32::from_le_bytes(bytes)))
}

pub(super) fn visible_difference<'a>(
    inp: Inputs<'a, '_>,
) -> impl FnMut(&SessionRow, &SessionRow) -> bool + 'a {
    let mut target = None;
    let mut replay = None;
    let mut next = 0;
    move |row, last| {
        let Some((var, value)) = *target.get_or_insert_with(|| {
            first_int(inp, last, &inp.trace.seek(last.frame_source.top as usize))
        }) else {
            return false;
        };
        let raw = row.frame_source.top as usize;
        if raw < next {
            return false;
        }
        let cursor = replay.get_or_insert_with(|| inp.trace.forward());
        while next < raw {
            cursor.advance(inp.trace);
            next += 1;
        }
        next += 1;
        first_int(inp, row, cursor.advance(inp.trace).unwrap())
            .is_some_and(|(v, n)| std::ptr::eq(var, v) && value != n)
    }
}
