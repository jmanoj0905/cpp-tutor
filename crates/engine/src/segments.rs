//! Only records spanning feeds need a contiguous bridge. Each sealed block
//! owns the input ranges that contain its payloads, even after unlink.
use crate::store::Event;
use std::sync::Arc;
use yoke::Yoke;

#[derive(Clone)]
pub struct LogRange {
    pub(crate) offset: u64,
    pub(crate) bytes: Arc<[u8]>,
}

impl LogRange {
    pub fn new(offset: u64, bytes: Arc<[u8]>) -> Self {
        Self { offset, bytes }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub start: u32,
    pub len: u32,
}

#[derive(Clone, Copy)]
pub(crate) enum Pending {
    Alloc(u64, u64, u8),
    Free(u64, u8),
    Error(u8, u64, u64, Span),
    Stdout(u8, Span),
}

#[derive(yoke::Yokeable)]
pub(crate) struct Payload<'a> {
    log: Option<&'a [u8]>,
    ranges: &'a [LogRange],
    pub events: Vec<Event<'a>>,
}

impl<'a> Payload<'a> {
    pub fn unique_bytes(&self, last: &mut Option<*const u8>) -> usize {
        // A range shared by consecutive blocks is consecutive in log order.
        self.log
            .into_iter()
            .chain(self.ranges.iter().map(|r| &r.bytes[..]))
            .filter(|bytes| last.replace(bytes.as_ptr()) != Some(bytes.as_ptr()))
            .map(<[u8]>::len)
            .sum()
    }

    pub fn slice(&self, span: Span) -> &'a [u8] {
        if span.len == 0 {
            return &[];
        }
        let (bytes, start) = match self.log {
            Some(log) => (log, span.start as usize),
            None => {
                let i = self
                    .ranges
                    .partition_point(|r| r.offset <= span.start as u64);
                let r = &self.ranges[i - 1];
                (&r.bytes[..], (span.start as u64 - r.offset) as usize)
            }
        };
        &bytes[start..start + span.len as usize]
    }

    fn new(log: Option<&'a [u8]>, ranges: &'a [LogRange], pending: &[Pending]) -> Self {
        let mut p = Self {
            log,
            ranges,
            events: Vec::new(),
        };
        p.events = pending
            .iter()
            .map(|e| match *e {
                Pending::Alloc(addr, size, kind) => Event::Alloc { addr, size, kind },
                Pending::Free(addr, kind) => Event::Free { addr, kind },
                Pending::Error(kind, size, addr, s) => Event::Error {
                    kind,
                    size,
                    addr,
                    message: p.slice(s),
                },
                Pending::Stdout(fd, s) => Event::Stdout {
                    fd,
                    bytes: p.slice(s),
                },
            })
            .collect();
        p
    }
}

pub(crate) enum Backing<'a> {
    Borrowed(Payload<'a>),
    Owned(Yoke<Payload<'static>, Arc<[LogRange]>>),
}

impl<'a> Backing<'a> {
    pub fn seal(log: Option<&'a [u8]>, ranges: Vec<LogRange>, pending: &[Pending]) -> Self {
        match log {
            Some(bytes) => Self::Borrowed(Payload::new(Some(bytes), &[], pending)),
            None => Self::Owned(Yoke::attach_to_cart(ranges.into(), |ranges| {
                Payload::new(None, ranges, pending)
            })),
        }
    }

    pub fn get(&self) -> &Payload<'_> {
        match self {
            Self::Borrowed(p) => p,
            Self::Owned(y) => y.get(),
        }
    }
}
