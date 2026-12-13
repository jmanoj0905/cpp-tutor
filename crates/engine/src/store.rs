//! The trace store: steps as a struct-of-arrays, dirty-line deltas as
//! offsets into the (borrowed, typically mmapped) log, an event arena with a
//! per-step index, and a memory checkpoint every [`CHECKPOINT_EVERY`] steps.
//!
//! Step indexing. Raw steps are `0..len()`. `events(i)` are the records that
//! arrived after STEP `i - 1` and before STEP `i`; within a step, events apply
//! first and the step's dirty lines last (the recorder's lines describe the
//! state after every preceding event). Records after the final STEP (a crash's
//! ERROR, trailing stdout, frees during exit) attach to a *virtual end step*
//! `len()`: `events(len())` == `trailing_events()`, and `seek(len())` is the
//! last step's memory with those events applied.
//!
//! Checkpoint `k > 0` is the memory *before* step `k * K` (its events not
//! yet applied). Checkpoint 0 is the memory *after* step 0 (the seed image
//! when there are no steps): step 0 carries every line dirtied since
//! startup (ld.so, libc init, the stack), so replaying it on every early
//! seek would dominate them. `seek(i)` clones checkpoint `i / K` by
//! reference and replays at most `K` steps into a page overlay.

use crate::memory::{AllocMap, Mem, MemoryView, PageVec};
use std::fmt;
use std::sync::Arc;
use tracelog::format::LINE_REC_SIZE;
use tracelog::{Arch, LogError, LogReader, Record};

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
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IndexError::Log(e) => write!(f, "tracelog: {e}"),
        }
    }
}
impl std::error::Error for IndexError {}
impl From<LogError> for IndexError {
    fn from(e: LogError) -> Self {
        IndexError::Log(e)
    }
}

struct Checkpoint {
    pages: PageVec,
    allocs: Arc<AllocMap>,
    /// The first step not yet applied.
    next: usize,
}

#[derive(yoke::Yokeable)]
pub struct Trace<'a> {
    log: &'a [u8],
    arch: Arch,
    exe_path: &'a str,
    load_base: u64,
    // steps, struct-of-arrays
    ip: Vec<u64>,
    sp: Vec<u64>,
    fp: Vec<u64>,
    line: Vec<i32>,
    ret_reg: Vec<u64>,
    flags: Vec<u8>,
    /// Byte offset of the step's line payload in `log`, and its line count.
    delta_start: Vec<usize>,
    dirty_start: Vec<usize>,
    dirty: Vec<u64>,
    /// `len() + 2` entries: events(i) = events[event_start[i]..event_start[i + 1]].
    event_start: Vec<u32>,
    events: Vec<Event<'a>>,
    /// fd 1 bytes, joined; `stdout_end[i]` = length visible at step i.
    stdout: Vec<u8>,
    stdout_end: Vec<usize>,
    checkpoints: Vec<Checkpoint>,
    truncated: bool,
    max_steps: bool,
    exit_code: Option<i32>,
}

impl<'a> Trace<'a> {
    pub fn index(log: &'a [u8]) -> Result<Trace<'a>, IndexError> {
        Self::index_with_seed(log, &[])
    }

    pub fn index_with_seed(log: &'a [u8], seed: &[Segment]) -> Result<Trace<'a>, IndexError> {
        let reader = LogReader::new(log)?;
        let hdr = reader.header().clone();
        // ~150 bytes per step is a rough floor; it only sizes the first allocation.
        let guess = log.len() / 256;
        let mut t = Trace {
            log,
            arch: hdr.arch,
            exe_path: hdr.exe_path,
            load_base: hdr.load_base,
            ip: Vec::with_capacity(guess),
            sp: Vec::with_capacity(guess),
            fp: Vec::with_capacity(guess),
            line: Vec::with_capacity(guess),
            ret_reg: Vec::with_capacity(guess),
            flags: Vec::with_capacity(guess),
            delta_start: Vec::with_capacity(guess),
            dirty_start: vec![0],
            dirty: Vec::new(),
            event_start: vec![0],
            events: Vec::new(),
            stdout: Vec::new(),
            stdout_end: Vec::with_capacity(guess),
            checkpoints: Vec::new(),
            truncated: false,
            max_steps: false,
            exit_code: None,
        };

        let mut mem = Mem::new(&[], Arc::new(AllocMap::new()));
        for s in seed {
            mem.write_defined(s.addr, s.bytes);
        }
        t.checkpoint(&mem);

        let log_base = log.as_ptr() as usize;
        let mut it = reader.records();
        for rec in it.by_ref() {
            match rec {
                Record::Step {
                    ip,
                    sp,
                    fp,
                    line,
                    ret_reg,
                    flags,
                    n_lines,
                    lines,
                } => {
                    apply_lines(&mut mem, lines);
                    t.ip.push(ip);
                    t.sp.push(sp);
                    t.fp.push(fp);
                    t.line.push(line);
                    t.ret_reg.push(ret_reg);
                    t.flags.push(flags);
                    t.delta_start.push(lines.as_ptr() as usize - log_base);
                    t.dirty.extend(
                        lines
                            .chunks_exact(LINE_REC_SIZE)
                            .map(|rec| u64::from_le_bytes(rec[..8].try_into().unwrap())),
                    );
                    debug_assert_eq!(
                        t.dirty.len() - t.dirty_start.last().unwrap(),
                        n_lines as usize
                    );
                    t.dirty_start.push(t.dirty.len());
                    t.event_start.push(t.events.len() as u32);
                    t.stdout_end.push(t.stdout.len());
                    if t.ip.len() == 1 {
                        // Replace the seed checkpoint (see the module docs).
                        t.checkpoints.clear();
                        t.checkpoint(&mem);
                    } else if t.ip.len().is_multiple_of(CHECKPOINT_EVERY) {
                        t.checkpoint(&mem);
                    }
                }
                Record::Alloc { addr, size, kind } => {
                    mem.alloc(addr, size, kind);
                    t.events.push(Event::Alloc { addr, size, kind });
                }
                Record::Free { addr, kind } => {
                    mem.free(addr);
                    t.events.push(Event::Free { addr, kind });
                }
                Record::Error {
                    kind,
                    size,
                    addr,
                    message,
                } => t.events.push(Event::Error {
                    kind,
                    size,
                    addr,
                    message,
                }),
                Record::Stdout { fd, bytes } => {
                    if fd == 1 {
                        t.stdout.extend_from_slice(bytes);
                    }
                    t.events.push(Event::Stdout { fd, bytes });
                }
                Record::MaxSteps => t.max_steps = true,
                Record::End { exit_code } => t.exit_code = Some(exit_code),
            }
        }
        // close the virtual end step
        t.event_start.push(t.events.len() as u32);
        t.stdout_end.push(t.stdout.len());
        t.truncated = it.truncated();
        debug_assert_eq!(t.checkpoints.len(), t.len() / CHECKPOINT_EVERY + 1);
        Ok(t)
    }

    fn checkpoint(&mut self, mem: &Mem) {
        let (pages, allocs) = mem.snapshot();
        let next = if self.checkpoints.is_empty() {
            self.ip.len().min(1)
        } else {
            self.ip.len()
        };
        self.checkpoints.push(Checkpoint {
            pages,
            allocs,
            next,
        });
    }

    /// Number of raw (complete) steps.
    pub fn len(&self) -> usize {
        self.ip.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ip.is_empty()
    }

    pub fn arch(&self) -> Arch {
        self.arch
    }

    /// The header's runtime base of the main executable (PIE load bias; 0
    /// for a non-PIE, or when the recorder could not find the mapping).
    pub fn load_base(&self) -> u64 {
        self.load_base
    }

    pub fn exe_path(&self) -> &'a str {
        self.exe_path
    }

    /// Panics if `i >= len()`.
    pub fn step(&self, i: usize) -> StepInfo {
        StepInfo {
            ip: self.ip[i],
            sp: self.sp[i],
            fp: self.fp[i],
            line: self.line[i],
            ret_reg: self.ret_reg[i],
            flags: self.flags[i],
        }
    }

    /// Events attached before step `i`; `i == len()` gives the trailing events.
    pub fn events(&self, i: usize) -> &[Event<'a>] {
        &self.events[self.event_start[i] as usize..self.event_start[i + 1] as usize]
    }

    /// Cache-line base addresses written at one raw step.
    pub fn dirty_lines(&self, raw: usize) -> &[u64] {
        &self.dirty[self.dirty_start[raw]..self.dirty_start[raw + 1]]
    }

    /// Heap lifetime events after a and up to and including b.
    pub fn allocations_between(&self, a: usize, b: usize) -> impl Iterator<Item = &Event<'a>> {
        let start = self.event_start[a + 1] as usize;
        let end = self.event_start[b + 1] as usize;
        self.events[start..end]
            .iter()
            .filter(|e| matches!(e, Event::Alloc { .. } | Event::Free { .. }))
    }

    /// Records after the last STEP (and before END, if any).
    pub fn trailing_events(&self) -> &[Event<'a>] {
        self.events(self.len())
    }

    /// The joined fd-1 output written up to and including step `i`'s events
    /// (`i == len()` gives all of it).
    pub fn stdout_at(&self, i: usize) -> &[u8] {
        &self.stdout[..self.stdout_end[i]]
    }

    /// The log ended on a partial or corrupt record (watchdog kill, crash).
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn max_steps_exceeded(&self) -> bool {
        self.max_steps
    }

    /// From END; `None` when the run hit MAX_STEPS or was killed.
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    /// Memory as of step `i` (its events and dirty lines applied). `i ==
    /// len()` is the virtual end step. Panics if `i > len()`.
    pub fn seek(&self, i: usize) -> MemoryView<'_> {
        assert!(i <= self.len(), "seek({i}) past end step {}", self.len());
        let c = i / CHECKPOINT_EVERY;
        let cp = &self.checkpoints[c];
        let mut mem = Mem::new(&cp.pages, cp.allocs.clone());
        for s in cp.next..=i {
            for e in self.events(s) {
                match *e {
                    Event::Alloc { addr, size, kind } => mem.alloc(addr, size, kind),
                    Event::Free { addr, .. } => mem.free(addr),
                    _ => {}
                }
            }
            if s < self.len() {
                let start = self.delta_start[s];
                let n = self.dirty_lines(s).len() * LINE_REC_SIZE;
                apply_lines(&mut mem, &self.log[start..start + n]);
            }
        }
        MemoryView { mem }
    }
}

#[inline]
fn apply_lines(mem: &mut Mem, lines: &[u8]) {
    for rec in lines.chunks_exact(LINE_REC_SIZE) {
        let addr = u64::from_le_bytes(rec[..8].try_into().unwrap());
        mem.write_line(addr, &rec[8..72], &rec[72..136]);
    }
}
