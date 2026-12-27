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
//! A followed model is the model a full decode gives, except that a
//! rewritten cell's raw value is missing
//! (`every_streamed_model_equals_its_full_decode`).

use crate::analysis::Stop;
use crate::decode::{stack_floor, StepDecoder};
use crate::fxhash::FxHashSet;
use crate::model::{Addr, CellArena, CellRange, Kind, VisualMemory};
use crate::reads::ReadLog;
use crate::session::{Session, SessionRow};
use crate::store::{Event, ForwardReplay};
use std::cell::RefCell;

/// How a row's model came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change<'a> {
    /// Decoded anew: nothing is known about how it relates to the others.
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

struct Slot {
    /// Its caches go with the model's arena.
    decoder: StepDecoder,
    model: VisualMemory,
    /// What the model was read from; `None` when it cannot be followed.
    log: Option<Box<RefCell<ReadLog>>>,
    row: usize,
    raw: usize,
    /// Text the full decode wrote; updates only add to it.
    text: u32,
    used: u64,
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
    lines: Vec<u32>,
    touched: Vec<u32>,
    decoded: usize,
}

/// Text added by updates before the arena is started afresh.
const SPARE_TEXT: u32 = 1 << 20;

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
            decoded: 0,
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
        match &mut self.slots[self.current].log {
            Some(log) => log.get_mut().number_cells().collect(),
            None => FxHashSet::default(),
        }
    }

    /// Rows decoded in full so far.
    pub fn decoded(&self) -> usize {
        self.decoded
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
        self.row = Some(i);
        self.clock += 1;
        // A row before the current memory gets a seek of its own.
        let forward = self.memory.at() == Some(raw);
        if forward {
            if let Some(k) = (0..self.slots.len()).find(|&k| self.steady(k, i)) {
                self.current = k;
                if self.update(i, raw) {
                    return Some(Change::Values(&self.touched));
                }
                self.decode(k, i, forward);
                return Some(Change::Whole);
            }
        }
        let k = if self.slots.len() < SLOTS {
            self.slots.push(Slot {
                decoder: StepDecoder::default(),
                model: VisualMemory::default(),
                log: None,
                row: 0,
                raw: 0,
                text: 0,
                used: 0,
            });
            self.slots.len() - 1
        } else {
            (0..SLOTS)
                .min_by_key(|&k| (self.usable(k), self.slots[k].used))
                .unwrap_or(0)
        };
        self.current = k;
        self.decode(k, i, forward);
        Some(Change::Whole)
    }

    fn usable(&self, k: usize) -> bool {
        let s = &self.slots[k];
        s.log.is_some() && s.raw >= self.blocks_changed
    }

    /// Whether row `i` shows the same variables of the same frames as slot
    /// `k`, so that only memory can make a difference.
    fn steady(&self, k: usize, i: usize) -> bool {
        let s = self.s;
        let (a, b) = (s.row(self.slots[k].row), s.row(i));
        self.usable(k)
            && plain(b)
            && s.same_scope_between(self.slots[k].row, i)
            && stack_floor(s.trace(), a.raw as usize) == stack_floor(s.trace(), b.raw as usize)
    }

    /// Brings the current slot's model up to row `i`; false when that takes
    /// a full decode.
    fn update(&mut self, i: usize, raw: usize) -> bool {
        let slot = &mut self.slots[self.current];
        let a = &mut slot.model.cells;
        if a.mark() > slot.text.saturating_add(SPARE_TEXT.max(slot.text)) {
            return false;
        }
        let Some(log) = &mut slot.log else {
            return false;
        };
        let log = log.get_mut();
        self.lines.clear();
        if raw - slot.raw > log.len() as usize {
            self.lines.extend(0..log.len());
        } else {
            for r in slot.raw + 1..=raw {
                let dirty = self.s.trace().dirty_lines(r).iter();
                self.lines.extend(dirty.filter_map(|&l| log.line_index(l)));
            }
            self.lines.sort_unstable();
            self.lines.dedup();
        }
        let mem = self.memory.view();
        let touched = &mut self.touched;
        for &l in &self.lines {
            if !log.follow(l, mem, |addr, number, cell, changed| {
                if changed {
                    number.show(mem, a, cell, addr);
                }
                touched.push(cell);
            }) {
                return false;
            }
        }
        touched.sort_unstable();
        (slot.row, slot.raw, slot.used) = (i, raw, self.clock);
        true
    }

    fn decode(&mut self, k: usize, i: usize, forward: bool) {
        self.decoded += 1;
        self.touched.clear();
        let slot = &mut self.slots[k];
        let mut arena = std::mem::take(&mut slot.model).into_arena();
        let row = self.s.row(i);
        let followed = forward && plain(row);
        if followed {
            let mut log = slot.log.take().unwrap_or_default();
            log.get_mut().clear();
            self.memory.view_mut().log = Some(log);
        } else {
            slot.log = None;
        }
        let m = if forward {
            self.s
                .decode_from(i, self.memory.view(), &mut slot.decoder, &mut arena)
        } else {
            self.s.decode_with(i, &mut slot.decoder, &mut arena)
        };
        if let Some(mut log) = self.memory.view_mut().log.take() {
            let l = log.get_mut();
            for r in std::iter::once(m.globals)
                .chain(m.frames.iter().map(|f| f.cells))
                .chain(std::iter::once(m.heap))
            {
                numbers(&m.cells, r, l);
            }
            l.seal(self.memory.view());
            slot.log = Some(log);
        }
        slot.text = m.cells.mark();
        slot.model = m;
        (slot.row, slot.raw, slot.used) = (i, row.raw as usize, self.clock);
    }
}

/// A row that shows only its own raw step.
fn plain(r: &SessionRow) -> bool {
    r.ret_value.is_none() && r.frame_source.iter().all(|&x| x == r.raw)
}

/// Reports the numbers under `r` that no enclosing value repeats in its own
/// text or arranges by.
fn numbers(a: &CellArena, r: CellRange, log: &mut ReadLog) {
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
}
