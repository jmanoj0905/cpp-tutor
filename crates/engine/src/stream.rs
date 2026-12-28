//! The models of many rows in order, for whole-trace work.
//!
//! Decoding a row costs what the program's visible data costs, but from one
//! row to the next usually only a number or two changes. The stream decodes
//! a row in full, remembers what it read ([`crate::reads`]), and then keeps
//! the model up to date by rewriting the numbers whose bytes changed. It
//! decodes in full again when anything else did: a pointer, a size, a
//! heap block.
//!
//! A model is a function of the row's frames and scope and of the bytes
//! read, so it can also be put aside while the program is in another scope
//! and taken up again later: a loop body that declares a variable switches
//! between two models. The stream keeps the last few ([`SLOTS`]).
//!
//! A row that none of them follows takes the place of the least useful one.
//! A call or a return leaves the callers as they were, so if both show plain
//! data only, the callers' frames stay and just the others are decoded
//! ([`ModelStream::callers_to_keep`]).
//!
//! A followed model is the model a full decode gives, and so is one with
//! kept frames (`every_streamed_model_equals_its_full_decode`), with two
//! exceptions. The arena also holds the cells of frames that are gone. And
//! raw values ([`Cell::raw`](crate::model::Cell::raw)) are not kept up: a
//! rewritten cell has none, and what encloses it still has the old one. Only
//! writing a model out as JSON needs them, so read the displayed values.

use crate::analysis::Stop;
use crate::decode::{stack_floor, StepDecoder};
use crate::dwarf::TypeId;
use crate::fxhash::{FxHashMap, FxHashSet};
use crate::model::{Addr, CellArena, CellRange, Kind, VisualMemory};
use crate::reads::{At, ReadLogs};
use crate::session::{Session, SessionRow};
use crate::store::{Event, ForwardReplay};
use std::cell::RefCell;

/// How a row's model came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change<'a> {
    /// Decoded anew, all or part of it: nothing is known about how it
    /// relates to the others.
    Whole,
    /// The model its slot had before, with the same cells at the same
    /// indices. Only the shown values of these numbers may differ (in index
    /// order). Every number whose memory changed since the previous *row* is
    /// among them too, whichever slot that row was in. After a change of
    /// slot, a value under a frame can also differ from the previous row's
    /// for another reason: two scopes can use one name.
    Values(&'a [u32]),
}

/// Models kept.
pub const SLOTS: usize = 8;

#[derive(Default)]
struct Slot {
    /// Its caches go with the model's arena.
    decoder: StepDecoder,
    model: VisualMemory,
    /// What the model was read from; `None` when nothing of it can be used
    /// again.
    log: Option<Box<RefCell<ReadLogs>>>,
    /// The log has all there is, so the model can be followed. Of a call or a
    /// return it lacks something in the top frame, which is not only from the
    /// row's own step.
    whole: bool,
    row: usize,
    raw: usize,
    /// Text the full decode wrote; updates only add to it.
    text: u32,
    /// Cells of frames that are gone.
    unused: usize,
    used: u64,
}

impl Slot {
    /// The same model again, for another row to change.
    fn copy(&self) -> Slot {
        Slot {
            decoder: StepDecoder::default(),
            model: self.model.clone(),
            log: self.log.clone(),
            ..*self
        }
    }

    /// Whether so much of the arena is of no use that it had better be
    /// started afresh.
    fn spent(&self) -> bool {
        let a = &self.model.cells;
        a.mark() > self.text.saturating_add(SPARE_TEXT.max(self.text))
            || self.unused > SPARE_CELLS.max(a.len() - self.unused)
    }
}

pub struct ModelStream<'s> {
    s: &'s Session,
    memory: ForwardReplay,
    slots: Vec<Slot>,
    current: usize,
    row: Option<usize>,
    /// The raw step of the last heap block made or freed. A model from
    /// before it is not followed.
    blocks_changed: usize,
    clock: u64,
    lines: Vec<At>,
    touched: Vec<u32>,
    /// The types known to be plain data, or not.
    plain: FxHashMap<TypeId, bool>,
    decoded: usize,
    reused: usize,
}

/// Text added by updates before the arena is started afresh.
const SPARE_TEXT: u32 = 1 << 20;
/// The same for unused cells: a small model is not worth it.
const SPARE_CELLS: usize = 1 << 10;

impl<'s> ModelStream<'s> {
    pub fn new(s: &'s Session) -> Self {
        ModelStream {
            s,
            memory: s.trace().forward(),
            slots: Vec::new(),
            current: 0,
            row: None,
            blocks_changed: 0,
            clock: 0,
            lines: Vec::new(),
            touched: Vec::new(),
            plain: FxHashMap::default(),
            decoded: 0,
            reused: 0,
        }
    }

    /// The model of the row last advanced to.
    pub fn model(&self) -> &VisualMemory {
        &self.slots[self.current].model
    }

    /// The slot (below [`SLOTS`]) of [`Self::model`]. What a consumer knows
    /// about a slot's cells holds until the slot's next [`Change::Whole`].
    pub fn slot(&self) -> usize {
        self.current
    }

    /// The cells [`Change::Values`] can name for this slot. None for a call
    /// or a return, which the next row cannot follow.
    pub fn numbers(&mut self) -> FxHashSet<u32> {
        let slot = &mut self.slots[self.current];
        match &mut slot.log {
            Some(log) if slot.whole => log.get_mut().number_cells().collect(),
            _ => FxHashSet::default(),
        }
    }

    /// Rows decoded in full so far.
    pub fn decoded(&self) -> usize {
        self.decoded
    }

    /// Rows so far for which an earlier row's model kept a caller's frame.
    pub fn reused(&self) -> usize {
        self.reused
    }

    /// Moves to row `i`, at or after the current one. Rows in between are
    /// passed over at no cost beyond replaying their memory. Loops should use
    /// [`Self::advance_until`]: this makes a new [`Stop`] at every call.
    pub fn advance_to(&mut self, i: usize) -> Change<'_> {
        self.advance_until(i, &Stop::default())
            .expect("nothing stops it")
    }

    /// The same, or `None` once stopped, which a long replay notices half
    /// way. The stream is then still at the row it was at, and can go on.
    pub fn advance_until(&mut self, i: usize, stop: &Stop) -> Option<Change<'_>> {
        debug_assert!(self.row.is_none_or(|r| r <= i));
        if stop.is_set() {
            return None;
        }
        self.touched.clear();
        if self.row == Some(i) {
            return Some(Change::Values(&self.touched));
        }
        let raw = self.s.row(i).raw as usize;
        let trace = self.s.trace();
        while self.memory.at().is_none_or(|at| at < raw) {
            // Memory is between rows here, so no slot may be read from it.
            if stop.is_set() {
                return None;
            }
            self.memory.advance(trace);
            let at = self.memory.at().unwrap_or(0);
            let block = |e: &Event| matches!(e, Event::Alloc { .. } | Event::Free { .. });
            if trace.events(at).iter().any(block) {
                self.blocks_changed = at;
            }
        }
        // From here on slots change, and nothing stops it.
        self.row = Some(i);
        self.clock += 1;
        // A row before the current memory gets a seek of its own.
        let forward = self.memory.at() == Some(raw);
        let steady = (0..self.slots.len()).find(|&k| forward && self.steady(k, i));
        if let Some(k) = steady {
            self.current = k;
            if self.update(i, raw) {
                return Some(Change::Values(&self.touched));
            }
        } else {
            self.current = self.slot_for(i, forward);
        }
        if !(forward && self.renew(i, raw)) {
            self.decode(i, forward);
        }
        Some(Change::Whole)
    }

    /// The slot for a row that none follows: a new one while there is room,
    /// then the one least likely to be followed again.
    fn slot_for(&mut self, i: usize, forward: bool) -> usize {
        if self.slots.len() == SLOTS {
            return (0..SLOTS)
                .min_by_key(|&k| (self.usable(k), self.slots[k].used))
                .unwrap_or(0);
        }
        let k = self.current;
        let copy = forward && k < self.slots.len() && self.callers_to_keep(k, i).is_some();
        self.slots.push(if copy {
            self.slots[k].copy()
        } else {
            Slot::default()
        });
        self.slots.len() - 1
    }

    /// Whether slot `k` can be followed.
    fn usable(&self, k: usize) -> bool {
        let s = &self.slots[k];
        s.log.is_some() && s.whole && s.raw >= self.blocks_changed
    }

    /// Whether row `i` shows the same variables of the same frames as slot
    /// `k`, so that only memory can make a difference.
    fn steady(&self, k: usize, i: usize) -> bool {
        let s = self.s;
        let (a, b) = (s.row(self.slots[k].row), s.row(i));
        self.usable(k)
            && own_step(b)
            && s.same_scope_between(self.slots[k].row, i)
            && stack_floor(s.trace(), a.raw as usize, false)
                == stack_floor(s.trace(), b.raw as usize, false)
    }

    /// Brings the current slot's model up to row `i`; false when that takes
    /// a full decode.
    fn update(&mut self, i: usize, raw: usize) -> bool {
        if self.slots[self.current].spent() || !self.follow(raw) {
            return false;
        }
        self.touched.sort_unstable();
        let slot = &mut self.slots[self.current];
        (slot.row, slot.raw, slot.used) = (i, raw, self.clock);
        true
    }

    /// Rewrites the numbers of the current slot whose bytes changed up to
    /// raw step `raw`, where the memory is; false when others did.
    fn follow(&mut self, raw: usize) -> bool {
        let slot = &mut self.slots[self.current];
        let Some(log) = &mut slot.log else {
            return false;
        };
        let log = log.get_mut();
        self.lines.clear();
        if raw - slot.raw > log.len() {
            self.lines.extend(log.entries());
        } else {
            for r in slot.raw + 1..=raw {
                let dirty = self.s.trace().dirty_lines(r).iter();
                self.lines.extend(dirty.flat_map(|&l| log.readers(l)));
            }
            self.lines.sort_unstable();
            self.lines.dedup();
        }
        let mem = self.memory.view();
        let (a, touched) = (&mut slot.model.cells, &mut self.touched);
        self.lines.iter().all(|&l| {
            log.follow(l, mem, |addr, number, cell, changed| {
                if changed {
                    number.show(mem, a, cell, addr);
                }
                touched.push(cell);
            })
        })
    }

    /// How many outer frames of slot `k` row `i` can keep; none when it has
    /// to be decoded in full.
    ///
    /// A frame's cells are a function of the frame, of the bytes read and of
    /// where the stack ends, once nothing else on screen has a say. So both
    /// rows must show plain data only: no pointers and containers, hence no
    /// links and no claims on heap blocks. The frames must be the same
    /// callers, in the same calls. What was running before or is now is
    /// decoded again: its scope moves, and it may come from another step.
    /// They must also have been read from above both ends of the stack.
    fn callers_to_keep(&mut self, k: usize, i: usize) -> Option<usize> {
        let (s, slot) = (self.s, &self.slots[k]);
        let log = slot.log.as_ref()?.borrow();
        if !log.by_frame() || slot.raw < self.blocks_changed || slot.spent() {
            return None;
        }
        let (a, b) = (s.row(slot.row), s.row(i));
        let keep = a.frames.same_callers(&b.frames);
        let mut ends = [a, b]
            .map(|r| stack_floor(s.trace(), r.raw as usize, false))
            .into_iter();
        let clear = ends.all(|end| log.clear_of(keep, end));
        drop(log);
        (clear && self.plain_frames(i, keep)).then_some(keep)
    }

    /// Makes the current slot's model that of row `i` by decoding only the
    /// frames it cannot keep; false when that takes a full decode.
    fn renew(&mut self, i: usize, raw: usize) -> bool {
        let Some(keep) = self.callers_to_keep(self.current, i) else {
            return false;
        };
        if let Some(log) = &mut self.slots[self.current].log {
            log.get_mut().keep(keep);
        }
        if !self.follow(raw) {
            return false;
        }
        let slot = &mut self.slots[self.current];
        let m = &mut slot.model;
        for f in m.frames.drain(keep..) {
            slot.unused += cells_under(&m.cells, f.cells);
        }
        let row = self.s.row(i);
        if let Some(log) = &mut slot.log {
            log.get_mut().extend(row.frames.len());
        }
        let mem = self.memory.view_mut();
        mem.log = slot.log.take();
        let done = self.s.decode_inner_from(i, mem, &mut slot.decoder, m);
        self.settle(i, Some(keep));
        self.reused += usize::from(done && keep > 0);
        done
    }

    fn decode(&mut self, i: usize, forward: bool) {
        self.decoded += 1;
        let row = self.s.row(i);
        let by_frame = forward && self.plain_globals() && self.plain_frames(i, 0);
        let slot = &mut self.slots[self.current];
        let mut arena = std::mem::take(&mut slot.model).into_arena();
        let mut log = slot.log.take();
        if forward && (by_frame || own_step(row)) {
            let log = log.get_or_insert_default();
            log.get_mut().start(by_frame.then_some(row.frames.len()));
        } else {
            log = None;
        }
        self.memory.view_mut().log = log;
        slot.model = if forward {
            self.s
                .decode_from(i, self.memory.view(), &mut slot.decoder, &mut arena)
        } else {
            self.s.decode_with(i, &mut slot.decoder, &mut arena)
        };
        slot.text = slot.model.cells.mark();
        slot.unused = 0;
        if by_frame && !slot.decoder.as_named {
            // Nothing says whose reads are whose.
            self.memory.view_mut().log = None;
        }
        self.settle(i, None);
    }

    /// Finishes the current slot once row `i` is decoded into it: takes back
    /// the log, and notes in it the numbers of what is not `kept`: with the
    /// globals, that many outer frames.
    fn settle(&mut self, i: usize, kept: Option<usize>) {
        let row = self.s.row(i);
        let slot = &mut self.slots[self.current];
        let m = &slot.model;
        slot.whole = own_step(row);
        slot.log = self.memory.view_mut().log.take();
        if let Some(log) = &mut slot.log {
            let log = log.get_mut();
            if kept.is_none() {
                log.globals();
                numbers(&m.cells, m.globals, log);
            }
            for (d, f) in m.frames.iter().enumerate().skip(kept.unwrap_or(0)) {
                log.frame(d);
                numbers(&m.cells, f.cells, log);
            }
            numbers(&m.cells, m.heap, log);
            log.seal(self.memory.view());
        }
        (slot.row, slot.raw, slot.used) = (i, row.raw as usize, self.clock);
    }

    /// Whether every global is plain data
    /// ([`Decoder::plain`](crate::decode::Decoder::plain)).
    fn plain_globals(&mut self) -> bool {
        let globals = self.s.program().model.globals().iter();
        globals.map(|g| g.ty).all(|ty| self.plain_type(ty))
    }

    /// Whether the frames of row `i` from the `outside`-th on show plain
    /// data only.
    fn plain_frames(&mut self, i: usize, outside: usize) -> bool {
        let (model, frames) = (&self.s.program().model, &self.s.row(i).frames);
        let own = (outside..frames.len()).map(|d| &frames[d]);
        own.filter_map(|f| Some((f.func?, f.location.pc)))
            .flat_map(|(func, pc)| model.vars_in_scope(func, pc))
            .all(|v| self.plain_type(v.ty))
    }

    fn plain_type(&mut self, ty: TypeId) -> bool {
        let (model, slots) = (&self.s.program().model, &self.slots);
        *self
            .plain
            .entry(ty)
            .or_insert_with(|| slots[0].decoder.registry().plain(model, ty))
    }
}

/// A row that shows only its own raw step. Only the top frame can come from
/// another.
fn own_step(r: &SessionRow) -> bool {
    r.ret_value.is_none() && r.frame_source.top == r.raw
}

/// How many cells are under `r`, all told.
fn cells_under(a: &CellArena, r: CellRange) -> usize {
    let nested = a.cells(r).iter().filter_map(|c| c.children);
    r.len as usize + nested.map(|kids| cells_under(a, kids)).sum::<usize>()
}

/// Reports the numbers under `r` that no enclosing value repeats in its own
/// text or arranges by.
fn numbers(a: &CellArena, r: CellRange, log: &mut ReadLogs) {
    for i in r.indices() {
        let c = a.cell(i as u32);
        let open = match c.kind {
            Kind::Scalar => {
                if let Some(Addr::Num(addr)) = c.address {
                    log.shown(addr, i as u32);
                }
                false
            }
            Kind::Struct | Kind::Array => true,
            Kind::Container => c.container_kind.is_some_and(|k| {
                matches!(a.get(k), "vector" | "array" | "deque" | "queue" | "stack")
            }),
            Kind::Reference | Kind::Summary => false,
        };
        if let (true, Some(kids)) = (open, c.children) {
            numbers(a, kids, log);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus;

    /// The id and value of every cell.
    fn shown(m: &VisualMemory) -> Vec<(&str, &str)> {
        let cells = m.cells.all_cells().iter();
        cells
            .map(|c| (m.cells.get(c.id), m.cells.get(c.display_value)))
            .collect()
    }

    #[test]
    fn stop_reaches_into_a_long_replay() {
        let mut tried = false;
        corpus::recordings(|name, s| {
            if name != "long_run" {
                return;
            }
            tried = true;
            let (early, last) = (5, s.rows() - 1);
            let mut stream = ModelStream::new(s);
            stream.advance_to(early);
            let from = stream.memory.at().unwrap();
            assert!(from + 3 < s.row(last).raw as usize);

            // One check on entry, then one before each of three raw steps.
            assert!(stream.advance_until(last, &Stop::after(4)).is_none());
            assert_eq!(stream.memory.at(), Some(from + 3));
            assert_eq!(stream.row, Some(early));
            let full = s.model_at(early, &mut CellArena::default());
            assert_eq!(shown(stream.model()), shown(&full));

            stream.advance_to(last);
            let full = s.model_at(last, &mut CellArena::default());
            assert_eq!(shown(stream.model()), shown(&full));
        });
        assert!(tried, "long_run is missing");
    }

    /// Stopped before each row in turn, also half way through the replay to
    /// it, a stream is still at the row before.
    #[test]
    fn a_stopped_stream_goes_on_from_where_it_was() {
        let s = corpus::open("calls");
        let mut stream = ModelStream::new(&s);
        let full = |i| s.model_at(i, &mut CellArena::default());
        let text = |m: &VisualMemory| {
            let mut out = String::new();
            for r in std::iter::once(m.globals).chain(m.frames.iter().map(|f| f.cells)) {
                for c in m.cells.cells(r) {
                    out += m.cells.get(c.id);
                    out += m.cells.get(c.display_value);
                }
            }
            out
        };
        let mut stopped = 0;
        for i in 0..s.rows() {
            for checks in 0..3 {
                if i == 0 || stream.advance_until(i, &Stop::after(checks)).is_some() {
                    break;
                }
                stopped += 1;
                assert_eq!(stream.row, Some(i - 1));
                assert_eq!(text(stream.model()), text(&full(i - 1)), "before row {i}");
            }
            stream.advance_to(i);
            assert_eq!(text(stream.model()), text(&full(i)), "row {i}");
        }
        assert!(stopped > s.rows(), "{stopped}");
        assert!(stream.reused() > 0);
    }
}
