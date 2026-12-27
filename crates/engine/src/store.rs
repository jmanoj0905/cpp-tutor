//! The trace store: steps as a struct-of-arrays, dirty-line deltas as
//! offsets into a borrowed log or sealed ranges, an event arena with a
//! per-step index, and adaptive memory checkpoints.
//!
//! Step indexing. Raw steps are `0..len()`. `events(i)` are the records that
//! arrived after STEP `i - 1` and before STEP `i`; within a step, events apply
//! first and the step's dirty lines last (the recorder's lines describe the
//! state after every preceding event). Records after the final STEP (a crash's
//! ERROR, trailing stdout, frees during exit) attach to a *virtual end step*
//! `len()`: `events(len())` == `trailing_events()`, and `seek(len())` is the
//! last step's memory with those events applied.
//!
//! Each later checkpoint is the memory *before* a step (its events not
//! yet applied). Checkpoint 0 is the memory *after* step 0 (the seed image
//! when there are no steps): step 0 carries every line dirtied since
//! startup (ld.so, libc init, the stack), so replaying it on every early
//! seek would dominate them. `seek(i)` takes the preceding checkpoint by
//! reference and replays into a page overlay.

use crate::builder::Index;
use crate::checkpoints::CheckpointSet;
use crate::memory::{Mem, MemoryView};
use crate::segments::{Backing, Span};
use std::fmt;
use std::sync::Arc;
use std::sync::OnceLock;
use tracelog::format::line_record_size;
use tracelog::{Arch, LineIter, LogError, LogReader};

pub const CHECKPOINT_EVERY: usize = 64;

/// Registers of one raw step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepInfo {
    pub ip: u64,
    pub sp: u64,
    pub fp: u64,
    pub line: i32,
    pub ret_reg: u64,
    pub flags: u8,
}

/// A non-STEP record, borrowing its payload from the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event<'a> {
    Alloc {
        addr: u64,
        size: u64,
        kind: u8,
    },
    Free {
        addr: u64,
        kind: u8,
    },
    Error {
        kind: u8,
        size: u64,
        addr: u64,
        message: &'a [u8],
    },
    Stdout {
        fd: u8,
        bytes: &'a [u8],
    },
}

/// An initial memory image (an ELF segment's file bytes); fully defined.
#[derive(Debug, Clone, Copy)]
pub struct Segment<'a> {
    pub addr: u64,
    pub bytes: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexError {
    /// The header is unreadable; a cut or corrupt body is `truncated()` instead.
    Log(LogError),
    NonContiguous,
    HeaderMismatch,
    TooLarge,
    Corrupt(u64),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IndexError::Log(e) => write!(f, "tracelog: {e}"),
            Self::NonContiguous => f.write_str("non-contiguous log ranges"),
            Self::HeaderMismatch => f.write_str("log header changed"),
            Self::TooLarge => f.write_str("tracelog exceeds 32-bit offsets"),
            Self::Corrupt(at) => write!(f, "corrupt tracelog at byte {at}"),
        }
    }
}
impl std::error::Error for IndexError {}
impl From<LogError> for IndexError {
    fn from(e: LogError) -> Self {
        IndexError::Log(e)
    }
}

pub(crate) const BLOCK: usize = 4096;

/// Capacity-based store metrics for a published version.
#[derive(Debug, Default)]
pub struct StoreStats {
    pub column_bytes: usize,
    pub checkpoint_spacing: usize,
    pub checkpoint_bytes: usize,
    pub max_replay_lines: usize,
    pub max_replay_events: usize,
    pub log_bytes: usize,
    pub shared_blocks: usize,
}

#[derive(Default, Clone)]
pub(crate) struct Columns {
    pub ip: Vec<u64>,
    pub sp: Vec<u64>,
    pub fp: Vec<u64>,
    pub ret_reg: Vec<u64>,
    pub line: Vec<i32>,
    pub flags: Vec<u8>,
    pub delta: Vec<u32>,
    pub dirty: Vec<u64>,
    // Absent when each step has exactly one dirty line, or no events, respectively.
    pub dirty_end: Vec<u32>,
    pub event_end: Vec<u32>,
    pub stdout_base: u32,
    pub stdout_ends: Vec<(u32, u32)>,
    /// The callee-saved register, at the steps where it changed.
    pub saved: Vec<(u32, u64)>,
}

pub(crate) struct Block<'a> {
    pub cols: Columns,
    pub data: Backing<'a>,
}

impl Block<'_> {
    fn event_end(&self, n: usize) -> usize {
        if n == 0 || self.cols.event_end.is_empty() {
            0
        } else {
            self.cols.event_end[n - 1] as usize
        }
    }
    fn dirty(&self, i: usize) -> &[u64] {
        let c = &self.cols;
        if c.dirty_end.is_empty() {
            return &c.dirty[i..i + 1];
        }
        let start = if i == 0 {
            0
        } else {
            c.dirty_end[i - 1] as usize
        };
        &c.dirty[start..c.dirty_end[i] as usize]
    }
}

#[derive(yoke::Yokeable, Clone)]
pub struct Trace<'a> {
    pub(crate) has_vbits: bool,
    pub(crate) arch: Arch,
    pub(crate) exe_path: Arc<str>,
    pub(crate) load_base: u64,
    pub(crate) len: usize,
    pub(crate) blocks: Vec<Arc<Block<'a>>>,
    pub(crate) checkpoints: CheckpointSet,
    pub(crate) stdout: OnceLock<Vec<u8>>,
    pub(crate) truncated: bool,
    pub(crate) max_steps: bool,
    /// Whether the callee-saved register is kept: see
    /// [`crate::TraceBuilder::keep_saved`].
    pub(crate) keep_saved: bool,
    pub(crate) exit_code: Option<i32>,
}

impl<'a> Trace<'a> {
    pub fn index(log: &'a [u8]) -> Result<Trace<'a>, IndexError> {
        Self::index_with_seed(log, &[])
    }

    pub fn index_with_seed(log: &'a [u8], seed: &[Segment]) -> Result<Trace<'a>, IndexError> {
        let reader = LogReader::new(log)?;
        u32::try_from(log.len()).map_err(|_| IndexError::TooLarge)?;
        let mut index = Index::new(reader.header(), seed, Some(log));
        let mut records = reader.records();
        for record in records.by_ref() {
            index.apply(record, None);
        }
        Ok(index.finish(records.truncated()))
    }

    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn arch(&self) -> Arch {
        self.arch
    }
    pub fn load_base(&self) -> u64 {
        self.load_base
    }
    pub fn exe_path(&self) -> &str {
        &self.exe_path
    }

    pub fn step(&self, i: usize) -> StepInfo {
        let c = &self.blocks[i / BLOCK].cols;
        let j = i % BLOCK;
        StepInfo {
            ip: c.ip[j],
            sp: c.sp[j],
            fp: c.fp[j],
            line: c.line[j],
            ret_reg: c.ret_reg[j],
            flags: c.flags[j],
        }
    }

    /// The callee-saved register of the log's `saved` field, if step `i` is
    /// where it changed.
    pub(crate) fn new_saved(&self, i: usize) -> Option<u64> {
        let saved = &self.blocks[i / BLOCK].cols.saved;
        let at = saved.binary_search_by_key(&((i % BLOCK) as u32), |s| s.0);
        at.ok().map(|k| saved[k].1)
    }

    /// Events attached before step i, including the virtual end at len().
    pub fn events(&self, i: usize) -> &[Event<'_>] {
        assert!(i <= self.len);
        let b = &self.blocks[i / BLOCK];
        let all = &b.data.get().events;
        let j = i % BLOCK;
        let end = if i == self.len {
            all.len()
        } else {
            b.event_end(j + 1)
        };
        &all[b.event_end(j)..end]
    }
    pub fn trailing_events(&self) -> &[Event<'_>] {
        self.events(self.len)
    }
    pub fn dirty_lines(&self, i: usize) -> &[u64] {
        self.blocks[i / BLOCK].dirty(i % BLOCK)
    }

    /// Heap lifetime events after a and up to and including b.
    pub fn allocations_between(&self, a: usize, b: usize) -> impl Iterator<Item = &Event<'_>> {
        assert!(a <= b && b <= self.len);
        let start = a + 1;
        (start / BLOCK..=b / BLOCK)
            .flat_map(move |k| {
                let block = &self.blocks[k];
                let events = &block.data.get().events;
                let lo = if a == self.len {
                    events.len()
                } else {
                    block.event_end(start.saturating_sub(k * BLOCK))
                };
                let hi = if b == self.len || k < b / BLOCK {
                    events.len()
                } else {
                    block.event_end(b % BLOCK + 1)
                };
                &events[lo..hi]
            })
            .filter(|e| matches!(e, Event::Alloc { .. } | Event::Free { .. }))
    }

    pub fn stdout_len_at(&self, i: usize) -> usize {
        assert!(i <= self.len);
        let c = &self.blocks[i / BLOCK].cols;
        let n = c
            .stdout_ends
            .partition_point(|&(step, _)| step as usize <= i % BLOCK);
        if n == 0 {
            c.stdout_base as usize
        } else {
            c.stdout_ends[n - 1].1 as usize
        }
    }

    /// Contiguous compatibility view. Live consumers can use stdout_len_at
    /// and the original event slices without joining the historical output.
    pub fn stdout_at(&self, i: usize) -> &[u8] {
        let end = self.stdout_len_at(i);
        if end == 0 {
            return &[];
        }
        let out = self.stdout.get_or_init(|| {
            let mut out = Vec::with_capacity(self.stdout_len_at(self.len));
            for b in &self.blocks {
                for e in &b.data.get().events {
                    if let Event::Stdout { fd: 1, bytes } = e {
                        out.extend_from_slice(bytes);
                    }
                }
            }
            out
        });
        &out[..end]
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }
    pub fn max_steps_exceeded(&self) -> bool {
        self.max_steps
    }
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub(crate) fn replay(&self, i: usize, mem: &mut Mem<'_>) {
        for e in self.events(i) {
            match *e {
                Event::Alloc { addr, size, kind } => mem.alloc(addr, size, kind),
                Event::Free { addr, .. } => mem.free(addr, i as u32),
                _ => {}
            }
        }
        if i == self.len {
            return;
        }
        let b = &self.blocks[i / BLOCK];
        let count = b.dirty(i % BLOCK).len();
        if count == 0 {
            return;
        }
        let bytes = b.data.get().slice(Span {
            start: b.cols.delta[i % BLOCK],
            len: (count * line_record_size(self.has_vbits)) as u32,
        });
        for (addr, data, vbits) in LineIter::new(bytes, count as u32).expect("indexed STEP") {
            mem.write_line(addr, data, vbits);
        }
    }

    /// Memory after step i. At len(), includes the trailing events.
    pub fn seek(&self, i: usize) -> MemoryView<'_> {
        assert!(i <= self.len);
        let cp = self.checkpoints.before(i);
        let mut mem = Mem::new(&cp.pages, cp.allocs.clone());
        for s in cp.next..=i {
            self.replay(s, &mut mem);
        }
        MemoryView {
            mem,
            has_vbits: self.has_vbits,
            log: None,
            blank: Default::default(),
        }
    }
}

impl Trace<'_> {
    /// Linear diagnostic pass, outside feed and seek.
    pub fn store_stats(&self) -> StoreStats {
        let mut stats = StoreStats {
            checkpoint_bytes: self.checkpoints.bytes(),
            checkpoint_spacing: self.checkpoints.spacing,
            ..Default::default()
        };
        let mut last_range = None;
        for b in &self.blocks {
            let c = &b.cols;
            stats.shared_blocks += usize::from(Arc::strong_count(b) > 1);
            stats.column_bytes += size_of::<Columns>()
                + 8 * (c.ip.capacity()
                    + c.sp.capacity()
                    + c.fp.capacity()
                    + c.ret_reg.capacity()
                    + c.dirty.capacity())
                + 4 * (c.line.capacity()
                    + c.delta.capacity()
                    + c.dirty_end.capacity()
                    + c.event_end.capacity())
                + c.flags.capacity()
                + 16 * c.saved.capacity();
            stats.log_bytes += b.data.get().unique_bytes(&mut last_range);
        }
        let (mut lines, mut events) = (0, 0);
        for i in 1..=self.len {
            if i.is_multiple_of(stats.checkpoint_spacing) {
                lines = 0;
                events = 0;
            }
            if i < self.len {
                lines += self.dirty_lines(i).len();
            }
            events += self.events(i).len();
            stats.max_replay_lines = stats.max_replay_lines.max(lines);
            stats.max_replay_events = stats.max_replay_events.max(events);
        }
        stats
    }

    /// Can continue on a newer snapshot of the same run, without retaining
    /// the old snapshot or applying its virtual end twice.
    pub fn forward(&self) -> ForwardReplay {
        let cp = self.checkpoints.before(0);
        ForwardReplay {
            view: MemoryView {
                mem: Mem::from_snapshot(cp.pages.clone(), cp.allocs.clone()),
                has_vbits: self.has_vbits,
                log: None,
                blank: Default::default(),
            },
            next: 0,
            applied: cp.next,
        }
    }
}

pub struct ForwardReplay {
    view: MemoryView<'static>,
    next: usize,
    applied: usize,
}

impl ForwardReplay {
    /// The raw step whose memory [`Self::view`] shows, once advanced.
    pub(crate) fn at(&self) -> Option<usize> {
        self.next.checked_sub(1)
    }
    pub(crate) fn view(&self) -> &MemoryView<'static> {
        &self.view
    }
    pub(crate) fn view_mut(&mut self) -> &mut MemoryView<'static> {
        &mut self.view
    }
    /// Advance one real STEP. None means caught up to this version.
    pub fn advance(&mut self, trace: &Trace<'_>) -> Option<&MemoryView<'_>> {
        if self.next >= trace.len {
            return None;
        }
        if self.next >= self.applied {
            trace.replay(self.next, &mut self.view.mem);
        }
        self.next += 1;
        Some(&self.view)
    }
}
