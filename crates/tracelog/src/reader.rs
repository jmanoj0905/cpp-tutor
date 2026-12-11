use crate::format::*;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    BadMagic,
    UnsupportedVersion(u16),
    BadArch(u8),
    BadLineSize(u8),
    BadUtf8,
    /// The header itself is cut short.
    TruncatedHeader,
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for LogError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record<'a> {
    Step {
        ip: u64,
        sp: u64,
        fp: u64,
        line: i32,
        ret_reg: u64,
        flags: u8,
        n_lines: u32,
        /// `n_lines` * 136 raw bytes; iterate with [`LineIter`].
        lines: &'a [u8],
    },
    Alloc { addr: u64, size: u64, kind: u8 },
    Free { addr: u64, kind: u8 },
    Error { kind: u8, size: u64, addr: u64, message: &'a str },
    Stdout { fd: u8, bytes: &'a [u8] },
    MaxSteps,
    End { exit_code: i32 },
}

/// Iterates (line_addr, data, vbits) over a STEP's line payload without allocating.
#[derive(Debug, Clone)]
pub struct LineIter<'a> {
    buf: &'a [u8],
    left: u32,
}

impl<'a> LineIter<'a> {
    pub fn new(buf: &'a [u8], n_lines: u32) -> Self {
        debug_assert_eq!(buf.len(), n_lines as usize * LINE_REC_SIZE);
        LineIter { buf, left: n_lines }
    }
}

impl<'a> Iterator for LineIter<'a> {
    type Item = (u64, &'a [u8], &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        let (rec, rest) = self.buf.split_at(LINE_REC_SIZE);
        self.buf = rest;
        let addr = u64::from_le_bytes(rec[..8].try_into().unwrap());
        Some((addr, &rec[8..8 + LINE_SIZE], &rec[8 + LINE_SIZE..]))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left as usize, Some(self.left as usize))
    }
}

pub struct LogReader<'a> {
    header: Header<'a>,
    body: &'a [u8],
}

struct Cur<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Cur<'a> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }
    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        let mut shift = 0;
        loop {
            let b = self.u8()?;
            if shift < 64 {
                v |= ((b & 0x7f) as u64) << shift;
            }
            if b & 0x80 == 0 {
                return Some(v);
            }
            shift += 7;
        }
    }
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.b.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }
}

impl<'a> LogReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, LogError> {
        if bytes.len() >= 4 && bytes[..4] != MAGIC {
            return Err(LogError::BadMagic);
        }
        let mut c = Cur { b: bytes, pos: 0 };
        let magic = c.bytes(4).ok_or(LogError::TruncatedHeader)?;
        if magic != MAGIC {
            return Err(LogError::BadMagic);
        }
        let v = c.bytes(2).ok_or(LogError::TruncatedHeader)?;
        let version = u16::from_le_bytes([v[0], v[1]]);
        if version != VERSION {
            return Err(LogError::UnsupportedVersion(version));
        }
        let a = c.u8().ok_or(LogError::TruncatedHeader)?;
        let arch = Arch::from_u8(a).ok_or(LogError::BadArch(a))?;
        let line_size = c.u8().ok_or(LogError::TruncatedHeader)?;
        if line_size as usize != LINE_SIZE {
            return Err(LogError::BadLineSize(line_size));
        }
        let n = c.varint().ok_or(LogError::TruncatedHeader)? as usize;
        let p = c.bytes(n).ok_or(LogError::TruncatedHeader)?;
        let exe_path = std::str::from_utf8(p).map_err(|_| LogError::BadUtf8)?;
        Ok(LogReader {
            header: Header { version, arch, line_size, exe_path },
            body: &bytes[c.pos..],
        })
    }

    pub fn header(&self) -> &Header<'a> {
        &self.header
    }

    pub fn records(&self) -> RecordIter<'a> {
        RecordIter { c: Cur { b: self.body, pos: 0 }, truncated: false, done: false }
    }
}

pub struct RecordIter<'a> {
    c: Cur<'a>,
    truncated: bool,
    done: bool,
}

impl<'a> RecordIter<'a> {
    /// True once iteration stopped on a partial (or unparseable) trailing record.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    fn parse(&mut self) -> Option<Option<Record<'a>>> {
        // Outer None = partial record; inner None = clean end.
        let c = &mut self.c;
        if c.pos >= c.b.len() {
            return Some(None);
        }
        let tag = c.u8()?;
        let rec = match tag {
            TAG_STEP => {
                let ip = c.varint()?;
                let sp = c.varint()?;
                let fp = c.varint()?;
                let line = unzigzag(c.varint()?) as i32;
                let ret_reg = c.varint()?;
                let flags = c.varint()? as u8;
                let n = c.varint()?;
                let n_lines = u32::try_from(n).ok()?;
                let lines = c.bytes((n as usize).checked_mul(LINE_REC_SIZE)?)?;
                Record::Step { ip, sp, fp, line, ret_reg, flags, n_lines, lines }
            }
            TAG_ALLOC => Record::Alloc { addr: c.varint()?, size: c.varint()?, kind: c.varint()? as u8 },
            TAG_FREE => Record::Free { addr: c.varint()?, kind: c.varint()? as u8 },
            TAG_ERROR => {
                let kind = c.varint()? as u8;
                let size = c.varint()?;
                let addr = c.varint()?;
                let n = c.varint()? as usize;
                let message = std::str::from_utf8(c.bytes(n)?).ok()?;
                Record::Error { kind, size, addr, message }
            }
            TAG_STDOUT => {
                let fd = c.varint()? as u8;
                let n = c.varint()? as usize;
                Record::Stdout { fd, bytes: c.bytes(n)? }
            }
            TAG_MAX_STEPS => Record::MaxSteps,
            TAG_END => Record::End { exit_code: unzigzag(c.varint()?) as i32 },
            _ => return None, // unknown tag: nothing after it can be trusted
        };
        Some(Some(rec))
    }
}

impl<'a> Iterator for RecordIter<'a> {
    type Item = Record<'a>;
    fn next(&mut self) -> Option<Record<'a>> {
        if self.done {
            return None;
        }
        match self.parse() {
            Some(Some(r)) => Some(r),
            Some(None) => {
                self.done = true;
                None
            }
            None => {
                self.done = true;
                self.truncated = true;
                None
            }
        }
    }
}
