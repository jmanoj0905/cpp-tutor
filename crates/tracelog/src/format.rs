//! Constants and plain types shared by the reader and writer. See FORMAT.md.

pub const MAGIC: [u8; 4] = *b"CPTL";
pub const VERSION: u16 = 3;
/// No validity bytes are present in any STEP of this log.
pub const HDR_NO_VBITS: u8 = 1 << 0;
pub const LINE_SIZE: usize = 64;
/// Bytes per dirty line in a STEP payload: u64 LE address + data + vbits.
pub const LINE_REC_SIZE: usize = LINE_REC_SIZE_NO_VBITS + LINE_SIZE;
pub const LINE_REC_SIZE_NO_VBITS: usize = 8 + LINE_SIZE;

pub const fn line_record_size(has_vbits: bool) -> usize {
    if has_vbits {
        LINE_REC_SIZE
    } else {
        LINE_REC_SIZE_NO_VBITS
    }
}

pub const TAG_STEP: u8 = 1;
pub const TAG_ALLOC: u8 = 2;
pub const TAG_FREE: u8 = 3;
pub const TAG_ERROR: u8 = 4;
pub const TAG_STDOUT: u8 = 5;
pub const TAG_MAX_STEPS: u8 = 6;
pub const TAG_END: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    Amd64 = 1,
    Arm64 = 2,
}

impl Arch {
    pub fn from_u8(v: u8) -> Option<Arch> {
        match v {
            1 => Some(Arch::Amd64),
            2 => Some(Arch::Arm64),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header<'a> {
    pub version: u16,
    pub flags: u8,
    pub arch: Arch,
    pub line_size: u8,
    /// Runtime base of the main executable (PIE load bias; 0 for a non-PIE).
    pub load_base: u64,
    pub exe_path: &'a str,
}

impl Header<'_> {
    pub fn has_vbits(&self) -> bool {
        self.flags & HDR_NO_VBITS == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirtyLine {
    pub line_addr: u64,
    pub data: [u8; LINE_SIZE],
    pub vbits: [u8; LINE_SIZE],
}

/// Writer-side input for one STEP record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRec {
    pub ip: u64,
    pub sp: u64,
    pub fp: u64,
    pub line: i32,
    pub ret_reg: u64,
    /// The callee-saved register (see [`STEP_SAVED`]), when it changed.
    pub saved: Option<u64>,
    pub flags: u8,
    pub lines: Vec<DirtyLine>,
}

pub const FLAG_SUPERBLOCK_FIRST: u8 = 1;
pub const FLAG_RET: u8 = 2;
/// On the wire only (version 3): a varint with the callee-saved register
/// (x19 / rbx) follows the flags. GCC keeps the address of an object being
/// returned by value there.
pub const STEP_SAVED: u8 = 4;

pub fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

pub fn unzigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}
