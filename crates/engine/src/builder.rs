//! One forward pass for both the borrowed and growing trace stores.
use crate::checkpoints::CheckpointSet;
use crate::memory::{AllocMap, Mem};
use crate::segments::{Backing, LogRange, Pending, Span};
use crate::store::{Block, Columns, IndexError, Segment, Trace, BLOCK};
use std::sync::{Arc, OnceLock};
use tracelog::{Header, LineIter, Parsed, PrefixCursor, Record};

#[derive(Default, Clone)]
struct Tail {
    cols: Columns,
    events: Vec<Pending>,
    ranges: Vec<LogRange>,
}

impl Tail {
    fn seal(self, log: Option<&[u8]>) -> Arc<Block<'_>> {
        Arc::new(Block {
            cols: self.cols,
            data: Backing::seal(log, self.ranges, &self.events),
        })
    }
}

pub(crate) struct Index<'a> {
    log: Option<&'a [u8]>,
    trace: Trace<'a>,
    tail: Tail,
    stdout: u32,
    mem: Mem<'static>,
}

impl<'a> Index<'a> {
    pub fn new(h: &Header<'_>, seed: &[Segment<'_>], log: Option<&'a [u8]>) -> Self {
        let mut mem = Mem::new(&[], Arc::new(AllocMap::new()));
        for s in seed {
            mem.write_defined(s.addr, s.bytes);
        }
        let mut index = Self {
            log,
            mem,
            tail: Tail::default(),
            stdout: 0,
            trace: Trace {
                arch: h.arch,
                load_base: h.load_base,
                has_vbits: h.has_vbits(),
                exe_path: h.exe_path.into(),
                blocks: Vec::new(),
                checkpoints: CheckpointSet::new(),
                len: 0,
                stdout: OnceLock::new(),
                truncated: false,
                max_steps: false,
                keep_saved: false,
                exit_code: None,
            },
        };
        index.checkpoint();
        index
    }

    pub fn keep_saved(&mut self) {
        self.trace.keep_saved = true;
    }

    fn checkpoint(&mut self) {
        self.trace.checkpoints.save(&self.mem, self.trace.len);
    }

    // Each variable-sized payload is the final field of its record.
    pub fn apply(&mut self, record: Record<'_>, source: Option<(&LogRange, u32)>) {
        let mut span = |bytes: &[u8]| {
            let len = bytes.len() as u32;
            let start = if let Some((r, end)) = source {
                if len != 0
                    && self
                        .tail
                        .ranges
                        .last()
                        .is_none_or(|last| last.offset != r.offset)
                {
                    self.tail.ranges.push(r.clone());
                }
                end - len
            } else {
                (bytes.as_ptr() as usize - self.log.unwrap().as_ptr() as usize) as u32
            };
            Span { start, len }
        };
        let c = &mut self.tail.cols;
        let events = &mut self.tail.events;
        let n = c.ip.len();
        match record {
            Record::Step {
                ip,
                sp,
                fp,
                line,
                ret_reg,
                saved,
                flags,
                n_lines,
                lines,
            } => {
                c.ip.push(ip);
                c.sp.push(sp);
                c.fp.push(fp);
                c.line.push(line);
                c.ret_reg.push(ret_reg);
                c.flags.push(flags);
                if let (Some(v), true) = (saved, self.trace.keep_saved) {
                    c.saved.push((n as u32, v));
                }
                c.delta.push(span(lines).start);
                if n_lines != 1 && c.dirty_end.is_empty() {
                    c.dirty_end.extend(1..=n as u32);
                }
                for (addr, data, vbits) in LineIter::new(lines, n_lines).expect("validated STEP") {
                    self.mem.write_line(addr, data, vbits);
                    c.dirty.push(addr);
                }
                if n_lines != 1 || !c.dirty_end.is_empty() {
                    c.dirty_end.push(c.dirty.len() as u32);
                }
                if !events.is_empty() {
                    if c.event_end.is_empty() {
                        c.event_end.resize(n, 0);
                    }
                    c.event_end.push(events.len() as u32);
                }
                self.trace.len += 1;
                if self.trace.len == 1
                    || self
                        .trace
                        .len
                        .is_multiple_of(self.trace.checkpoints.spacing)
                {
                    self.checkpoint();
                }
                if n + 1 == BLOCK {
                    self.trace
                        .blocks
                        .push(std::mem::take(&mut self.tail).seal(self.log));
                    self.tail.cols.stdout_base = self.stdout;
                }
            }
            Record::Alloc { addr, size, kind } => {
                self.mem.alloc(addr, size, kind);
                events.push(Pending::Alloc(addr, size, kind));
            }
            Record::Free { addr, kind } => {
                self.mem.free(addr, self.trace.len as u32);
                events.push(Pending::Free(addr, kind));
            }
            Record::Error {
                kind,
                size,
                addr,
                message,
            } => events.push(Pending::Error(kind, size, addr, span(message))),
            Record::Stdout { fd, bytes } => {
                if fd == 1 {
                    self.stdout += bytes.len() as u32;
                    match c.stdout_ends.last_mut() {
                        Some((step, end)) if *step == n as u32 => *end = self.stdout,
                        _ => c.stdout_ends.push((n as u32, self.stdout)),
                    }
                }
                events.push(Pending::Stdout(fd, span(bytes)));
            }
            Record::MaxSteps => self.trace.max_steps = true,
            Record::End { exit_code } => self.trace.exit_code = Some(exit_code),
        }
    }

    pub fn finish(mut self, truncated: bool) -> Trace<'a> {
        self.trace.blocks.push(self.tail.seal(self.log));
        self.trace.truncated = truncated;
        self.trace
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FeedStats {
    /// Newly committed bytes, including any previously buffered partial item.
    pub bytes: u64,
    pub steps: usize,
    /// END or MAX_STEPS has been seen in this or any earlier feed.
    pub terminal: bool,
}

pub struct TraceBuilder {
    index: Index<'static>,
    version: u16,
    cursor: PrefixCursor,
    partial: Vec<u8>,
    minimum: usize,
    corrupt: bool,
}

impl TraceBuilder {
    pub fn new(header: &Header<'_>, seed: &[Segment<'_>]) -> Self {
        Self {
            index: Index::new(header, seed, None),
            version: header.version,
            cursor: PrefixCursor::new(),
            partial: Vec::new(),
            minimum: 0,
            corrupt: false,
        }
    }

    /// Configure before feeding. Checkpoint zero is always retained.
    pub fn with_checkpoint_budget(mut self, bytes: usize) -> Self {
        self.index.trace.checkpoints.budget = bytes;
        self
    }

    /// Supply consecutive absolute ranges beginning at byte zero. A short
    /// final item is buffered until a later feed or finish().
    pub fn feed(&mut self, range: LogRange) -> Result<FeedStats, IndexError> {
        let start = self.cursor.offset();
        if self.corrupt {
            return Err(IndexError::Corrupt(start));
        }
        if range.offset != start + self.partial.len() as u64 {
            return Err(IndexError::NonContiguous);
        }
        if range.bytes.len() as u64 > u32::MAX as u64 - range.offset {
            return Err(IndexError::TooLarge);
        }
        let before = self.index.trace.len;
        let mut input = &range.bytes[..];
        while !input.is_empty() {
            let offset = self.cursor.offset();
            let bridging = !self.partial.is_empty();
            let bytes = if bridging {
                let take = input.len().min(self.minimum - self.partial.len());
                self.partial.extend_from_slice(&input[..take]);
                input = &input[take..];
                if self.partial.len() < self.minimum {
                    break;
                }
                &self.partial[..]
            } else {
                input
            };
            match self.cursor.push(bytes) {
                Ok(Parsed::NeedMore { minimum }) => {
                    self.minimum = minimum;
                    if !bridging {
                        self.partial.extend_from_slice(input);
                        break;
                    }
                    continue;
                }
                Ok(Parsed::Header(h)) => {
                    let t = &self.index.trace;
                    if h.version != self.version
                        || h.arch != t.arch
                        || h.has_vbits() != t.has_vbits
                        || h.load_base != t.load_base
                        || h.exe_path != &*t.exe_path
                    {
                        self.corrupt = true;
                        return Err(IndexError::HeaderMismatch);
                    }
                }
                Ok(Parsed::Record(record)) => {
                    let bridge;
                    let owner = if bridging {
                        bridge = LogRange::new(offset, Arc::from(bytes));
                        &bridge
                    } else {
                        &range
                    };
                    self.index
                        .apply(record, Some((owner, self.cursor.offset() as u32)));
                }
                Err(_) => {
                    self.corrupt = true;
                    return Err(IndexError::Corrupt(offset));
                }
            }
            if bridging {
                if self.partial.capacity() > 64 * 1024 {
                    self.partial = Vec::new();
                } else {
                    self.partial.clear();
                }
            } else {
                input = &input[(self.cursor.offset() - offset) as usize..];
            }
        }
        let t = &self.index.trace;
        Ok(FeedStats {
            bytes: self.cursor.offset() - start,
            steps: t.len - before,
            terminal: t.exit_code.is_some() || t.max_steps,
        })
    }

    /// Keeps the callee-saved register, which shows locals that are returned
    /// by value. The old site had no way to find them, so a run at its limits
    /// goes without.
    pub fn keep_saved(&mut self) {
        self.index.keep_saved();
    }

    pub fn snapshot(&self) -> Trace<'static> {
        let mut t = self.index.trace.clone();
        t.blocks.push(self.index.tail.clone().seal(None));
        t
    }

    pub fn finish(self) -> Result<Trace<'static>, IndexError> {
        if self.cursor.offset() == 0 {
            return Err(tracelog::LogError::TruncatedHeader.into());
        }
        Ok(self.index.finish(self.corrupt || !self.partial.is_empty()))
    }
}
