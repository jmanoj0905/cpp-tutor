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
                "unsupported tracelog version {v} (expected 1 or {VERSION})"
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
        for i in 0..10 {
            let b = self.u8()?;
            if i == 9 && b > 1 {
                return None; // overflows u64 or overlong
            }
            v |= ((b & 0x7f) as u64) << (7 * i);
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None // more than 10 bytes
    }
    fn small(&mut self) -> Option<u8> {
        u8::try_from(self.varint()?).ok()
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
        if !matches!(version, 1 | VERSION) {
            return Err(LogError::UnsupportedVersion(version));
        }
        let a = c.u8().ok_or(LogError::TruncatedHeader)?;
        let arch = Arch::from_u8(a).ok_or(LogError::BadArch(a))?;
        let line_size = c.u8().ok_or(LogError::TruncatedHeader)?;
        if line_size as usize != LINE_SIZE {
            return Err(LogError::BadLineSize(line_size));
        }
        let flags = if version == 1 {
            0
        } else {
            c.u8().ok_or(LogError::TruncatedHeader)?
        };
        if flags & !HDR_NO_VBITS != 0 {
            return Err(LogError::BadHeaderFlags(flags));
        }
        let load_base = c.varint().ok_or(LogError::TruncatedHeader)?;
        let n = c.varint().ok_or(LogError::TruncatedHeader)? as usize;
        let p = c.bytes(n).ok_or(LogError::TruncatedHeader)?;
        let exe_path = std::str::from_utf8(p).map_err(|_| LogError::BadUtf8)?;
        Ok(LogReader {
            header: Header {
                version,
                flags,
                arch,
                line_size,
                load_base,
                exe_path,
            },
            body: &bytes[c.pos..],
        })
    }

    pub fn header(&self) -> &Header<'a> {
        &self.header
    }

    pub fn records(&self) -> RecordIter<'a> {
        RecordIter {
            stride: line_record_size(self.header.has_vbits()),
            c: Cur {
                b: self.body,
                pos: 0,
            },
            truncated: false,
            done: false,
        }
    }
}

pub struct RecordIter<'a> {
    stride: usize,
    c: Cur<'a>,
    truncated: bool,
    done: bool,
}

impl<'a> RecordIter<'a> {
    /// True once iteration stopped on a partial or corrupt trailing record.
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
                let line = i32::try_from(unzigzag(c.varint()?)).ok()?;
                let ret_reg = c.varint()?;
                let flags = c.small()?;
                if flags & !(FLAG_SUPERBLOCK_FIRST | FLAG_RET) != 0 {
                    return None;
                }
                let n = c.varint()?;
                let n_lines = u32::try_from(n).ok()?;
                let lines = c.bytes(usize::try_from(n).ok()?.checked_mul(self.stride)?)?;
                Record::Step {
                    ip,
                    sp,
                    fp,
                    line,
                    ret_reg,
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
                let n = c.varint()? as usize;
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
                let n = c.varint()? as usize;
                Record::Stdout {
                    fd,
                    bytes: c.bytes(n)?,
                }
            }
            TAG_MAX_STEPS => Record::MaxSteps,
            TAG_END => Record::End {
                exit_code: i32::try_from(unzigzag(c.varint()?)).ok()?,
            },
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
