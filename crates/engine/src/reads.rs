//! What a decoded step was read from, so that later steps can be compared
//! with it instead of being decoded again.
//!
//! While a [`ReadLogs`] is attached to a [`crate::memory::MemoryView`], it
//! collects every byte the decoder looked at. Most of them decide the shape
//! of the model (pointers, sizes, container internals): if one changes, the
//! step needs a full decode. The rest are plain numbers, whose cell shows
//! nothing but their own bytes ([`Number`]): those cells can be updated in
//! place.
//!
//! A byte is a number's only if that number's one read is the only read of
//! it and no container claims it ([`ReadLogs::opaque`]). Everything unclear
//! counts as shape, which costs time and never correctness.
//!
//! A model of plain data can have a log for the globals and one for each
//! frame ([`ReadLogs::start`]). A row with the same callers then keeps theirs
//! and drops the others ([`ReadLogs::keep`]). Frames next to each other share
//! lines, so every line knows all the logs that read it.

use crate::decode::{scalar::Number, STACK_SPAN};
use crate::fxhash::FxHashMap;
use crate::memory::MemoryView;

/// A 64-byte line of memory.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub data: [u8; 64],
    pub vbits: [u8; 64],
    pub mapped: u64,
}

impl Default for Line {
    fn default() -> Self {
        Line {
            data: [0; 64],
            vbits: [0; 64],
            mapped: 0,
        }
    }
}

impl Line {
    /// The bytes that differ.
    fn diff(&self, other: &Line) -> u64 {
        if self == other {
            return 0;
        }
        let mut d = self.mapped ^ other.mapped;
        for i in 0..64 {
            let same = self.data[i] == other.data[i] && self.vbits[i] == other.vbits[i];
            d |= u64::from(!same) << i;
        }
        d
    }
}

/// An entry of one of the logs.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct At {
    log: u32,
    entry: u32,
}

/// The end of a line's readers.
const NONE: At = At {
    log: u32::MAX,
    entry: u32::MAX,
};

#[derive(Clone)]
struct Entry {
    addr: u64,
    once: u64,
    /// Read again, or inside a container's own object.
    shared: u64,
    now: Line,
    /// The numbers starting in this line, as `index + 1` into `numbers`
    /// chained by `next`.
    first: u32,
    /// The line's reader before this one.
    before: At,
}

#[derive(Clone)]
struct Slot {
    addr: u64,
    number: Number,
    cell: u32,
    /// The entry of the line it starts in.
    entry: u32,
    next: u32,
}

const NO_CELL: u32 = u32::MAX;

/// What one part of a model was read from.
#[derive(Clone, Default)]
struct ReadLog {
    entries: Vec<Entry>,
    numbers: Vec<Slot>,
    /// The entry used last.
    last: u32,
    /// The lowest and the highest address sought. Once sealed, a frame's
    /// lowest is that of its callers too.
    lowest: Option<u64>,
    highest: Option<u64>,
}

impl ReadLog {
    fn clear(&mut self) {
        self.entries.clear();
        self.numbers.clear();
        self.last = 0;
        self.lowest = None;
        self.highest = None;
    }
}

/// What a model was read from: by the globals and the heap, and by each
/// frame, or all in one.
#[derive(Clone)]
pub(crate) struct ReadLogs {
    /// The globals' (or the only one), then the frames', outermost first.
    /// Those from `used` on are empty and wait to be used again.
    logs: Vec<ReadLog>,
    used: usize,
    by_frame: bool,
    /// The log that reads go to now.
    into: usize,
    /// Logs from here on are not sealed yet.
    open: usize,
    /// The last reader of each line.
    readers: FxHashMap<u64, At>,
    /// Entries in all logs.
    lines: usize,
    /// The slot of each number not sealed yet, by log and address.
    by_addr: FxHashMap<(u32, u64), u32>,
}

impl Default for ReadLogs {
    fn default() -> Self {
        ReadLogs {
            logs: vec![ReadLog::default()],
            used: 1,
            by_frame: false,
            into: 0,
            open: 0,
            readers: FxHashMap::default(),
            lines: 0,
            by_addr: FxHashMap::default(),
        }
    }
}

/// Bits `from..from + n` of a line.
fn bits(from: usize, n: usize) -> u64 {
    (if n >= 64 { !0 } else { (1u64 << n) - 1 }) << from
}

impl ReadLogs {
    /// Starts afresh, with a log for each of `frames`, or with one log for
    /// everything.
    pub fn start(&mut self, frames: Option<usize>) {
        self.readers.clear();
        for log in &mut self.logs[..self.used] {
            log.clear();
        }
        (self.used, self.open, self.lines) = (1, 0, 0);
        self.by_frame = frames.is_some();
        self.extend(frames.unwrap_or(0));
    }

    /// Makes room for the frames that are not kept, `frames` in all.
    pub fn extend(&mut self, frames: usize) {
        self.used = 1 + frames;
        if self.logs.len() < self.used {
            self.logs.resize_with(self.used, ReadLog::default);
        }
        self.into = 0;
        self.by_addr.clear();
    }

    /// Whether each frame has its own log.
    pub fn by_frame(&self) -> bool {
        self.by_frame
    }

    /// Drops the logs of all but the `frames` outermost frames.
    pub fn keep(&mut self, frames: usize) {
        let kept = 1 + frames;
        for k in kept..self.used {
            for e in 0..self.logs[k].entries.len() {
                self.forget(self.logs[k].entries[e].addr, kept as u32);
            }
        }
        for log in &mut self.logs[kept..self.used] {
            self.lines -= log.entries.len();
            log.clear();
        }
        self.used = kept;
        self.open = self.open.min(kept);
        self.into = 0;
    }

    /// Takes the logs from `kept` on out of a line's readers.
    fn forget(&mut self, line: u64, kept: u32) {
        let logs = &mut self.logs;
        let before = |logs: &[ReadLog], mut at: At| {
            while at != NONE && at.log >= kept {
                at = logs[at.log as usize].entries[at.entry as usize].before;
            }
            at
        };
        let Some(last) = self.readers.get_mut(&line) else {
            return;
        };
        *last = before(logs, *last);
        let mut at = *last;
        if at == NONE {
            self.readers.remove(&line);
        }
        while at != NONE {
            let next = before(
                logs,
                logs[at.log as usize].entries[at.entry as usize].before,
            );
            logs[at.log as usize].entries[at.entry as usize].before = next;
            at = next;
        }
    }

    /// Sends the reads that follow to the globals' log.
    pub fn globals(&mut self) {
        self.into = 0;
    }

    /// Sends the reads that follow to a frame's log, by its depth.
    pub fn frame(&mut self, depth: usize) {
        if self.by_frame {
            self.into = 1 + depth;
        }
    }

    /// The same, counted from the innermost frame.
    pub fn frame_from_top(&mut self, i: usize) {
        if self.by_frame {
            self.into = self.used.saturating_sub(1 + i);
        }
    }

    fn entry(&mut self, line: u64) -> (u32, &mut Entry) {
        let log = &mut self.logs[self.into];
        let hit = log
            .entries
            .get(log.last as usize)
            .is_some_and(|e| e.addr == line);
        if !hit {
            let new = At {
                log: self.into as u32,
                entry: log.entries.len() as u32,
            };
            let last = self.readers.entry(line).or_insert(NONE);
            // Another log can have read the line in between: then this one
            // has two entries of it, and each looks after its own reads.
            if last.log == new.log {
                log.last = last.entry;
            } else {
                log.entries.push(Entry {
                    addr: line,
                    once: 0,
                    shared: 0,
                    now: Line::default(),
                    first: 0,
                    before: std::mem::replace(last, new),
                });
                log.last = new.entry;
                self.lines += 1;
            }
        }
        (log.last, &mut log.entries[log.last as usize])
    }

    fn each(&mut self, addr: u64, len: usize, mut f: impl FnMut(&mut Entry, u64)) {
        let mut done = 0;
        while done < len {
            let Some(a) = addr.checked_add(done as u64) else {
                return;
            };
            let from = (a & 63) as usize;
            let n = (64 - from).min(len - done);
            f(self.entry(a & !63).1, bits(from, n));
            done += n;
        }
    }

    /// The value at `addr` was looked for, there or not.
    pub fn sought(&mut self, addr: u64) {
        let log = &mut self.logs[self.into];
        log.lowest = Some(log.lowest.map_or(addr, |a| a.min(addr)));
        log.highest = log.highest.max(Some(addr));
    }

    pub fn read(&mut self, addr: u64, len: usize) {
        self.sought(addr);
        self.each(addr, len, |e, b| {
            e.shared |= e.once & b;
            e.once |= b;
        });
    }

    /// A container's own object, whose bytes can decide how it is shown.
    pub fn opaque(&mut self, addr: u64, len: usize) {
        self.each(addr, len, |e, b| e.shared |= b);
    }

    /// The value about to be read at `addr` is a number.
    pub fn number(&mut self, addr: u64, number: Number) {
        let entry = self.entry(addr & !63).0;
        let numbers = &mut self.logs[self.into].numbers;
        let i = numbers.len() as u32;
        numbers.push(Slot {
            addr,
            number,
            cell: NO_CELL,
            entry,
            next: 0,
        });
        self.by_addr.insert((self.into as u32, addr), i);
    }

    /// Cell `cell` shows the number at `addr` and nothing else depends on it.
    pub fn shown(&mut self, addr: u64, cell: u32) {
        let Some(&i) = self.by_addr.get(&(self.into as u32, addr)) else {
            return;
        };
        let log = &mut self.logs[self.into];
        let s = &mut log.numbers[i as usize];
        let (from, size) = ((addr & 63) as usize, s.number.size as usize);
        // An unaligned number across two lines is left to the decoder.
        if from + size > 64 {
            return;
        }
        let e = &mut log.entries[s.entry as usize];
        if s.cell != NO_CELL {
            // Shown twice: so is this one.
            e.shared |= bits(from, size);
            return;
        }
        s.cell = cell;
        s.next = std::mem::replace(&mut e.first, i + 1);
    }

    /// Takes the lines of the logs not sealed yet as they are in `mem`, the
    /// memory that was read, and settles which bytes are shape.
    pub fn seal(&mut self, mem: &MemoryView) {
        for k in self.open..self.used {
            let above = if k > 1 { self.logs[k - 1].lowest } else { None };
            let log = &mut self.logs[k];
            log.lowest = match (log.lowest, above) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            for e in &mut log.entries {
                e.now = mem.line(e.addr);
                let mut free = 0;
                // Drop the slots whose bytes are not theirs alone.
                let mut at = e.first;
                let mut kept = 0;
                while at != 0 {
                    let s = &mut log.numbers[at as usize - 1];
                    let b = bits((s.addr & 63) as usize, s.number.size as usize);
                    let next = s.next;
                    if e.once & b == b && e.shared & b == 0 {
                        free |= b;
                        s.next = kept;
                        kept = at;
                    }
                    at = next;
                }
                e.first = kept;
                // From here on `once` is the shape's bytes.
                e.once &= !free;
            }
        }
        self.open = self.used;
    }

    /// Whether what the globals and the `frames` outermost frames show does
    /// not hang on where the stack ends, when it ends at `floor`: the frames
    /// were read from above it, and the globals from so far below that they
    /// are not taken for stack. A function's static variables are neither.
    pub fn clear_of(&self, frames: usize, floor: u64) -> bool {
        let outer = if frames > 0 {
            self.logs[frames].lowest
        } else {
            None
        };
        outer.is_none_or(|a| a >= floor)
            && self.logs[0]
                .highest
                .is_none_or(|a| a < floor.saturating_sub(STACK_SPAN))
    }

    /// The entries that hold `line`.
    pub fn readers(&self, line: u64) -> impl Iterator<Item = At> + '_ {
        let read = |at: At| (at != NONE).then_some(at);
        let last = self.readers.get(&line).copied();
        std::iter::successors(last, move |at| {
            read(self.logs[at.log as usize].entries[at.entry as usize].before)
        })
    }

    /// All of them.
    pub fn entries(&self) -> impl Iterator<Item = At> + '_ {
        let logs = self.logs[..self.used].iter().enumerate();
        logs.flat_map(|(k, log)| {
            (0..log.entries.len()).map(move |i| At {
                log: k as u32,
                entry: i as u32,
            })
        })
    }

    /// The cells that show a number, once sealed.
    pub fn number_cells(&self) -> impl Iterator<Item = u32> + '_ {
        self.logs[..self.used].iter().flat_map(|log| {
            log.entries.iter().flat_map(|e| {
                let slot = |i: u32| (i != 0).then(|| &log.numbers[i as usize - 1]);
                std::iter::successors(slot(e.first), move |s| slot(s.next)).map(|s| s.cell)
            })
        })
    }

    /// Lines read, counted once for each log.
    pub fn len(&self) -> usize {
        self.lines
    }

    /// Compares an entry with `mem`. False when its shape changed; otherwise
    /// calls `f(address, number, cell, changed)` for each number in it.
    pub fn follow(
        &mut self,
        at: At,
        mem: &MemoryView,
        mut f: impl FnMut(u64, Number, u32, bool),
    ) -> bool {
        let log = &mut self.logs[at.log as usize];
        let e = &mut log.entries[at.entry as usize];
        let now = mem.line(e.addr);
        let diff = now.diff(&e.now);
        if diff & e.once != 0 {
            return false;
        }
        e.now = now;
        let mut at = e.first;
        while at != 0 {
            let s = &log.numbers[at as usize - 1];
            let own = bits((s.addr & 63) as usize, s.number.size as usize);
            f(s.addr, s.number, s.cell, diff & own != 0);
            at = s.next;
        }
        true
    }
}
