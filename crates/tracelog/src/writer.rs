use crate::format::*;
use std::io::{self, Write};

pub struct LogWriter<W: Write> {
    w: W,
    has_vbits: bool,
}

fn varint(buf: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            buf.push(b);
            return;
        }
        buf.push(b | 0x80);
    }
}

impl<W: Write> LogWriter<W> {
    pub fn new(w: W, arch: Arch, load_base: u64, exe_path: &str) -> io::Result<Self> {
        Self::new_with_base_and_flags(w, arch, load_base, exe_path, 0)
    }

    /// Write a log for a zero-based executable.
    pub fn new_with_flags(w: W, arch: Arch, exe_path: &str, flags: u8) -> io::Result<Self> {
        Self::new_with_base_and_flags(w, arch, 0, exe_path, flags)
    }

    pub fn new_with_base_and_flags(
        mut w: W,
        arch: Arch,
        load_base: u64,
        exe_path: &str,
        flags: u8,
    ) -> io::Result<Self> {
        if flags & !HDR_NO_VBITS != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "reserved tracelog header flags",
            ));
        }
        let mut h = Vec::new();
        h.extend_from_slice(&MAGIC);
        h.extend_from_slice(&VERSION.to_le_bytes());
        h.push(arch as u8);
        h.push(LINE_SIZE as u8);
        h.push(flags);
        varint(&mut h, load_base);
        varint(&mut h, exe_path.len() as u64);
        h.extend_from_slice(exe_path.as_bytes());
        w.write_all(&h)?;
        Ok(LogWriter {
            w,
            has_vbits: flags & HDR_NO_VBITS == 0,
        })
    }

    pub fn step(&mut self, s: &StepRec) -> io::Result<()> {
        let mut b = Vec::with_capacity(64 + s.lines.len() * line_record_size(self.has_vbits));
        b.push(TAG_STEP);
        varint(&mut b, s.ip);
        varint(&mut b, s.sp);
        varint(&mut b, s.fp);
        varint(&mut b, zigzag(s.line as i64));
        varint(&mut b, s.ret_reg);
        let has_saved = if s.saved.is_some() { STEP_SAVED } else { 0 };
        varint(&mut b, (s.flags | has_saved) as u64);
        if let Some(v) = s.saved {
            varint(&mut b, v);
        }
        varint(&mut b, s.lines.len() as u64);
        for l in &s.lines {
            b.extend_from_slice(&l.line_addr.to_le_bytes());
            b.extend_from_slice(&l.data);
            if self.has_vbits {
                b.extend_from_slice(&l.vbits);
            }
        }
        self.w.write_all(&b)
    }

    pub fn alloc(&mut self, addr: u64, size: u64, kind: u8) -> io::Result<()> {
        let mut b = vec![TAG_ALLOC];
        varint(&mut b, addr);
        varint(&mut b, size);
        varint(&mut b, kind as u64);
        self.w.write_all(&b)
    }

    pub fn free(&mut self, addr: u64, kind: u8) -> io::Result<()> {
        let mut b = vec![TAG_FREE];
        varint(&mut b, addr);
        varint(&mut b, kind as u64);
        self.w.write_all(&b)
    }

    pub fn error(&mut self, kind: u8, size: u64, addr: u64, message: &str) -> io::Result<()> {
        let mut b = vec![TAG_ERROR];
        varint(&mut b, kind as u64);
        varint(&mut b, size);
        varint(&mut b, addr);
        varint(&mut b, message.len() as u64);
        b.extend_from_slice(message.as_bytes());
        self.w.write_all(&b)
    }

    pub fn stdout(&mut self, fd: u8, bytes: &[u8]) -> io::Result<()> {
        let mut b = vec![TAG_STDOUT];
        varint(&mut b, fd as u64);
        varint(&mut b, bytes.len() as u64);
        b.extend_from_slice(bytes);
        self.w.write_all(&b)
    }

    pub fn max_steps(&mut self) -> io::Result<()> {
        self.w.write_all(&[TAG_MAX_STEPS])
    }

    pub fn end(&mut self, exit_code: i32) -> io::Result<()> {
        let mut b = vec![TAG_END];
        varint(&mut b, zigzag(exit_code as i64));
        self.w.write_all(&b)
    }

    pub fn into_inner(self) -> W {
        self.w
    }
}
