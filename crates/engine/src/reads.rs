//! What a decoded step was read from, so that later steps can be compared
//! with it instead of being decoded again.
//!
//! While a [`ReadLog`] is attached to a [`crate::memory::MemoryView`], it
//! collects every byte the decoder looked at. Most of them decide the shape
//! of the model (pointers, sizes, container internals): if one changes, the
//! step needs a full decode. The rest are plain numbers, whose cell shows
//! nothing but their own bytes ([`Number`]): those cells can be updated in
//! place.
//!
//! A byte is a number's only if that number's one read is the only read of
//! it and no container claims it ([`ReadLog::opaque`]). Everything unclear
//! counts as shape, which costs time and never correctness.

use crate::decode::scalar::Number;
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

struct Entry {
    addr: u64,
    once: u64,
    /// Read again, or inside a container's own object.
    shared: u64,
    now: Line,
    /// The numbers starting in this line, as `index + 1` into `numbers`
    /// chained by `next`.
    first: u32,
}

struct Slot {
    addr: u64,
    number: Number,
    cell: u32,
    next: u32,
}

const NO_CELL: u32 = u32::MAX;

#[derive(Default)]
pub(crate) struct ReadLog {
    lines: FxHashMap<u64, u32>,
    entries: Vec<Entry>,
    numbers: Vec<Slot>,
    /// The slot of each number, by address.
    by_addr: FxHashMap<u64, u32>,
    /// The entry used last.
    last: u32,
}

/// Bits `from..from + n` of a line.
fn bits(from: usize, n: usize) -> u64 {
    (if n >= 64 { !0 } else { (1u64 << n) - 1 }) << from
}

impl ReadLog {
    pub fn clear(&mut self) {
        self.lines.clear();
        self.entries.clear();
        self.numbers.clear();
        self.by_addr.clear();
        self.last = 0;
    }

    fn entry(&mut self, line: u64) -> &mut Entry {
        let hit = self
            .entries
            .get(self.last as usize)
            .is_some_and(|e| e.addr == line);
        if !hit {
            let new = self.entries.len() as u32;
            self.last = *self.lines.entry(line).or_insert(new);
            if self.last == new {
                self.entries.push(Entry {
                    addr: line,
                    once: 0,
                    shared: 0,
                    now: Line::default(),
                    first: 0,
                });
            }
        }
        &mut self.entries[self.last as usize]
    }

    fn each(&mut self, addr: u64, len: usize, mut f: impl FnMut(&mut Entry, u64)) {
        let mut done = 0;
        while done < len {
            let Some(a) = addr.checked_add(done as u64) else {
                return;
            };
            let from = (a & 63) as usize;
            let n = (64 - from).min(len - done);
            f(self.entry(a & !63), bits(from, n));
            done += n;
        }
    }

    pub fn read(&mut self, addr: u64, len: usize) {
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
        let i = self.numbers.len() as u32;
        self.numbers.push(Slot {
            addr,
            number,
            cell: NO_CELL,
            next: 0,
        });
        self.by_addr.insert(addr, i);
    }

    /// Cell `cell` shows the number at `addr` and nothing else depends on it.
    pub fn shown(&mut self, addr: u64, cell: u32) {
        let Some(&i) = self.by_addr.get(&addr) else {
            return;
        };
        let s = &mut self.numbers[i as usize];
        let size = s.number.size as usize;
        if s.cell != NO_CELL {
            // Shown twice: leave it to the decoder.
            self.opaque(addr, size);
            return;
        }
        s.cell = cell;
        // An unaligned number across two lines is left to the decoder too.
        if (addr & 63) as usize + size > 64 {
            return;
        }
        let e = self.entry(addr & !63);
        let next = std::mem::replace(&mut e.first, i + 1);
        self.numbers[i as usize].next = next;
    }

    /// Takes the lines as they are in `mem`, the memory that was read, and
    /// settles which bytes are shape.
    pub fn seal(&mut self, mem: &MemoryView) {
        for e in &mut self.entries {
            e.now = mem.line(e.addr);
            let mut free = 0;
            // Drop the slots whose bytes are not theirs alone.
            let mut at = e.first;
            let mut kept = 0;
            while at != 0 {
                let s = &self.numbers[at as usize - 1];
                let (next, b) = (s.next, bits((s.addr & 63) as usize, s.number.size as usize));
                if e.once & b == b && e.shared & b == 0 {
                    free |= b;
                    self.numbers[at as usize - 1].next = kept;
                    kept = at;
                }
                at = next;
            }
            e.first = kept;
            // From here on `once` is the shape's bytes.
            e.once &= !free;
        }
    }

    pub fn line_index(&self, line: u64) -> Option<u32> {
        self.lines.get(&line).copied()
    }

    /// The cells that show a number, once sealed.
    pub fn number_cells(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.iter().flat_map(|e| {
            let slot = |i: u32| (i != 0).then(|| &self.numbers[i as usize - 1]);
            std::iter::successors(slot(e.first), move |s| slot(s.next)).map(|s| s.cell)
        })
    }

    /// Lines read.
    pub fn len(&self) -> u32 {
        self.entries.len() as u32
    }

    /// Compares entry `i` with `mem`. False when its shape changed;
    /// otherwise calls `f(address, number, cell, changed)` for each number
    /// in it.
    pub fn follow(
        &mut self,
        i: u32,
        mem: &MemoryView,
        mut f: impl FnMut(u64, Number, u32, bool),
    ) -> bool {
        let e = &mut self.entries[i as usize];
        let now = mem.line(e.addr);
        let diff = now.diff(&e.now);
        if diff & e.once != 0 {
            return false;
        }
        e.now = now;
        let mut at = e.first;
        while at != 0 {
            let s = &self.numbers[at as usize - 1];
            let own = bits((s.addr & 63) as usize, s.number.size as usize);
            f(s.addr, s.number, s.cell, diff & own != 0);
            at = s.next;
        }
        true
    }
}
