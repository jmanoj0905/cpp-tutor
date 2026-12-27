use crate::format::*;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    BadMagic,
    UnsupportedVersion(u16),
    BadHeaderFlags(u8),
    BadArch(u8),
    BadLineSize(u8),
    BadUtf8,
    /// The header itself is cut short.
    TruncatedHeader,
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(
                f,
                "unsupported tracelog version {v} (expected 1 to {VERSION})"
            ),
            Self::BadHeaderFlags(flags) => {
                write!(f, "unsupported tracelog header flags {flags:#04x}")
            }
            _ => write!(f, "{self:?}"),
        }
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
        /// The callee-saved register, on the steps where it changed.
        saved: Option<u64>,
        flags: u8,
        n_lines: u32,
        /// `n_lines` records of 136 or 72 bytes each; iterate with [`LineIter`].
        lines: &'a [u8],
    },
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
    MaxSteps,
    End {
        exit_code: i32,
    },
}

/// Iterates (line_addr, data, vbits) over a STEP's line payload without allocating.
#[derive(Debug, Clone)]
pub struct LineIter<'a> {
    buf: &'a [u8],
    left: u32,
    stride: usize,
}

impl<'a> LineIter<'a> {
    /// Returns None unless `buf` is exactly `n_lines` whole line records.
    pub fn new(buf: &'a [u8], n_lines: u32) -> Option<Self> {
        // The reader already delimited the payload using the header. A detached
        // record retains its count and byte length, which determine its layout.
        let fits = |width: usize| (n_lines as usize).checked_mul(width) == Some(buf.len());
        let stride = if fits(LINE_REC_SIZE) {
            LINE_REC_SIZE
        } else if fits(LINE_REC_SIZE_NO_VBITS) {
            LINE_REC_SIZE_NO_VBITS
        } else {
            return None;
        };
        Some(LineIter {
            buf,
            left: n_lines,
            stride,
        })
    }
}

impl<'a> Record<'a> {
    /// For a STEP record, iterate its dirty lines (no allocation).
    pub fn step_lines(&self) -> Option<LineIter<'a>> {
        match self {
            Record::Step { n_lines, lines, .. } => LineIter::new(lines, *n_lines),
            _ => None,
        }
    }
}

impl<'a> Iterator for LineIter<'a> {
    type Item = (u64, &'a [u8], &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        let (rec, rest) = self.buf.split_at(self.stride);
        self.buf = rest;
        let addr = u64::from_le_bytes(rec[..8].try_into().unwrap());
        let (data, vbits) = rec[8..].split_at(LINE_SIZE);
        let vbits = if vbits.is_empty() {
            &[0xff; LINE_SIZE]
        } else {
            vbits
        };
        Some((addr, data, vbits))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left as usize, Some(self.left as usize))
    }
}

pub struct LogReader<'a> {
    header: Header<'a>,
    body: &'a [u8],
}

/// A complete item, or the minimum total length of the current item needed
/// to make progress. No bytes are consumed on NeedMore or error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed<'a> {
    Header(Header<'a>),
    Record(Record<'a>),
    NeedMore { minimum: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Header(LogError),
    Corrupt,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header(e) => e.fmt(f),
            Self::Corrupt => f.write_str("corrupt tracelog field or tag"),
        }
    }
}
impl std::error::Error for ParseError {}

/// What the header says about the shape of each STEP.
#[derive(Clone, Copy)]
struct Layout {
    stride: usize,
    step_flags: u8,
}

impl Layout {
    fn of(header: &Header<'_>) -> Self {
        let saved = if header.version >= 3 { STEP_SAVED } else { 0 };
        Self {
            stride: line_record_size(header.has_vbits()),
            step_flags: FLAG_SUPERBLOCK_FIRST | FLAG_RET | saved,
        }
    }
}

#[derive(Clone, Default)]
pub struct PrefixCursor {
    offset: u64,
    layout: Option<Layout>,
}

impl PrefixCursor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start directly on a record boundary after reading the header elsewhere.
    pub fn records(header: &Header<'_>, offset: u64) -> Self {
        Self {
            offset,
            layout: Some(Layout::of(header)),
        }
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Supply bytes starting at offset(), including any uncommitted suffix
    /// from a previous call. References only borrow this call's input.
    pub fn push<'a>(&mut self, input: &'a [u8]) -> Result<Parsed<'a>, ParseError> {
        let mut c = Cur { b: input, pos: 0 };
        let parsed = match self.layout {
            Some(layout) => c.record(layout).map(Parsed::Record),
            None => c.header().map(Parsed::Header),
        };
        let item = match parsed {
            Err(Failure::Short(minimum)) => return Ok(Parsed::NeedMore { minimum }),
            Err(Failure::Header(e)) => return Err(ParseError::Header(e)),
            Err(Failure::Corrupt) => return Err(ParseError::Corrupt),
            Ok(item) => item,
        };
        self.offset = self
            .offset
            .checked_add(c.pos as u64)
            .ok_or(ParseError::Corrupt)?;
        if let Parsed::Header(h) = &item {
            self.layout = Some(Layout::of(h));
        }
        Ok(item)
    }
}

enum Failure {
    Short(usize),
    Header(LogError),
    Corrupt,
}

struct Cur<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Cur<'a> {
    fn u8(&mut self) -> Result<u8, Failure> {
        let v = *self.b.get(self.pos).ok_or(Failure::Short(self.pos + 1))?;
        self.pos += 1;
        Ok(v)
    }

    fn varint(&mut self) -> Result<u64, Failure> {
        let mut v = 0u64;
        for i in 0..10 {
            let b = self.u8()?;
            if i == 9 && b > 1 {
                return Err(Failure::Corrupt);
            }
            v |= ((b & 0x7f) as u64) << (7 * i);
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(Failure::Corrupt)
    }

    fn small(&mut self) -> Result<u8, Failure> {
        u8::try_from(self.varint()?).map_err(|_| Failure::Corrupt)
    }

    fn length(&mut self) -> Result<usize, Failure> {
        usize::try_from(self.varint()?).map_err(|_| Failure::Corrupt)
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], Failure> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= isize::MAX as usize)
            .ok_or(Failure::Corrupt)?;
        let s = self.b.get(self.pos..end).ok_or(Failure::Short(end))?;
        self.pos = end;
        Ok(s)
    }

    fn header(&mut self) -> Result<Header<'a>, Failure> {
        use Failure::Header as Bad;
        if self.bytes(4)? != MAGIC {
            return Err(Bad(LogError::BadMagic));
        }
        let v = self.bytes(2)?;
        let version = u16::from_le_bytes([v[0], v[1]]);
        if !matches!(version, 1..=VERSION) {
            return Err(Bad(LogError::UnsupportedVersion(version)));
        }
        let a = self.u8()?;
        let arch = Arch::from_u8(a).ok_or(Bad(LogError::BadArch(a)))?;
        let line_size = self.u8()?;
        if line_size as usize != LINE_SIZE {
            return Err(Bad(LogError::BadLineSize(line_size)));
        }
        let flags = if version == 1 { 0 } else { self.u8()? };
        if flags & !HDR_NO_VBITS != 0 {
            return Err(Bad(LogError::BadHeaderFlags(flags)));
        }
        let load_base = self.varint()?;
        let n = self.length()?;
        let exe_path = std::str::from_utf8(self.bytes(n)?).map_err(|_| Bad(LogError::BadUtf8))?;
        Ok(Header {
            version,
            flags,
            arch,
            line_size,
            load_base,
            exe_path,
        })
    }

    fn record(&mut self, layout: Layout) -> Result<Record<'a>, Failure> {
        let c = self;
        let tag = c.u8()?;
        let rec = match tag {
            TAG_STEP => {
                let ip = c.varint()?;
                let sp = c.varint()?;
                let fp = c.varint()?;
                let line = i32::try_from(unzigzag(c.varint()?)).map_err(|_| Failure::Corrupt)?;
                let ret_reg = c.varint()?;
                let flags = c.small()?;
                if flags & !layout.step_flags != 0 {
                    return Err(Failure::Corrupt);
                }
                let saved = match flags & STEP_SAVED {
                    0 => None,
                    _ => Some(c.varint()?),
                };
                let flags = flags & !STEP_SAVED;
                let n = c.varint()?;
                let n_lines = u32::try_from(n).map_err(|_| Failure::Corrupt)?;
                let lines = c.bytes(
                    usize::try_from(n)
                        .map_err(|_| Failure::Corrupt)?
                        .checked_mul(layout.stride)
                        .ok_or(Failure::Corrupt)?,
                )?;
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
                }
            }
            TAG_ALLOC => Record::Alloc {
                addr: c.varint()?,
                size: c.varint()?,
                kind: c.small()?,
            },
            TAG_FREE => Record::Free {
                addr: c.varint()?,
                kind: c.small()?,
            },
            TAG_ERROR => {
                let kind = c.small()?;
                let size = c.varint()?;
                let addr = c.varint()?;
                let n = c.length()?;
                let message = c.bytes(n)?;
                Record::Error {
                    kind,
                    size,
                    addr,
                    message,
                }
            }
            TAG_STDOUT => {
                let fd = c.small()?;
                let n = c.length()?;
                Record::Stdout {
                    fd,
                    bytes: c.bytes(n)?,
                }
            }
            TAG_MAX_STEPS => Record::MaxSteps,
            TAG_END => Record::End {
                exit_code: i32::try_from(unzigzag(c.varint()?)).map_err(|_| Failure::Corrupt)?,
            },
            _ => return Err(Failure::Corrupt), // unknown tag: nothing after it can be trusted
        };
        Ok(rec)
    }
}

impl<'a> LogReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, LogError> {
        let mut c = Cur { b: bytes, pos: 0 };
        let header = c.header().map_err(|e| match e {
            Failure::Header(e) => e,
            _ => LogError::TruncatedHeader,
        })?;
        Ok(Self {
            header,
            body: &bytes[c.pos..],
        })
    }

    pub fn header(&self) -> &Header<'a> {
        &self.header
    }

    pub fn records(&self) -> RecordIter<'a> {
        RecordIter {
            layout: Layout::of(&self.header),
            c: Cur {
                b: self.body,
                pos: 0,
            },
            truncated: false,
        }
    }
}

pub struct RecordIter<'a> {
    layout: Layout,
    c: Cur<'a>,
    truncated: bool,
}

impl RecordIter<'_> {
    /// True once iteration stopped on a partial or corrupt trailing record.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
}

impl<'a> Iterator for RecordIter<'a> {
    type Item = Record<'a>;
    fn next(&mut self) -> Option<Record<'a>> {
        if self.truncated || self.c.pos == self.c.b.len() {
            return None;
        }
        match self.c.record(self.layout) {
            Ok(r) => Some(r),
            Err(_) => {
                self.truncated = true;
                None
            }
        }
    }
}
