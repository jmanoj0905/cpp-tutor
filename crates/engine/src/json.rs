//! A hand-written, reusable JSON writer. Every JSON the engine emits goes
//! through it (never `serde_json::Value`).
//!
//! Commas are inserted automatically: each `begin_*` pushes a "first item"
//! bit, each value or key clears it. Strings are escaped the way
//! `JSON.stringify` does: `"` and `\` escaped, `\b \f \n \r \t` by name,
//! every other control character as `\u00XX`, and everything else
//! (non-ASCII included) passed through as UTF-8. Non-finite floats are
//! written as `null`, as `JSON.stringify` does.

use std::fmt::Write as _;

#[derive(Debug, Default, Clone)]
pub struct JsonWriter {
    buf: String,
    /// One entry per open container: `true` until its first item.
    first: Vec<bool>,
    /// A key was just written: the next value follows its `:` directly.
    after_key: bool,
}

impl JsonWriter {
    pub fn new() -> JsonWriter {
        JsonWriter::default()
    }

    /// Empties the buffer and nesting state, keeping the allocation.
    pub fn clear(&mut self) {
        self.buf.clear();
        self.first.clear();
        self.after_key = false;
    }

    pub fn as_str(&self) -> &str {
        &self.buf
    }

    pub fn into_string(self) -> String {
        self.buf
    }

    /// Separator before a value or key.
    fn sep(&mut self) {
        if self.after_key {
            self.after_key = false;
            return;
        }
        if let Some(f) = self.first.last_mut() {
            if *f {
                *f = false;
            } else {
                self.buf.push(',');
            }
        }
    }

    pub fn begin_object(&mut self) {
        self.sep();
        self.buf.push('{');
        self.first.push(true);
    }

    pub fn end_object(&mut self) {
        self.first.pop();
        self.buf.push('}');
    }

    pub fn begin_array(&mut self) {
        self.sep();
        self.buf.push('[');
        self.first.push(true);
    }

    pub fn end_array(&mut self) {
        self.first.pop();
        self.buf.push(']');
    }

    /// An object key; the next call writes its value.
    pub fn key(&mut self, k: &str) {
        self.sep();
        escape_into(&mut self.buf, k);
        // SAFETY: an ASCII byte keeps the buffer valid UTF-8.
        unsafe { self.buf.as_mut_vec() }.push(b':');
        self.after_key = true;
    }

    pub fn string(&mut self, s: &str) {
        self.sep();
        escape_into(&mut self.buf, s);
    }

    /// A string written through `fmt` (no intermediate allocation); the
    /// formatted text is escaped.
    pub fn string_fmt(&mut self, args: std::fmt::Arguments) {
        self.sep();
        self.buf.push('"');
        let start = self.buf.len();
        let _ = self.buf.write_fmt(args);
        if self.buf[start..].bytes().any(needs_escape) {
            let tail = self.buf.split_off(start);
            for c in tail.chars() {
                escape_char(&mut self.buf, c);
            }
        }
        self.buf.push('"');
    }

    pub fn u64(&mut self, v: u64) {
        self.sep();
        let _ = write!(self.buf, "{v}");
    }

    pub fn i64(&mut self, v: i64) {
        self.sep();
        let _ = write!(self.buf, "{v}");
    }

    /// `JSON.stringify` number formatting for the common cases: integral
    /// values without a fraction, non-finite values as `null`.
    pub fn f64(&mut self, v: f64) {
        self.sep();
        if !v.is_finite() {
            self.buf.push_str("null");
        } else if v == v.trunc() && v.abs() < 1e21 {
            let _ = write!(self.buf, "{}", v as i128);
        } else {
            let _ = write!(self.buf, "{v}");
        }
    }

    pub fn bool(&mut self, v: bool) {
        self.sep();
        self.buf.push_str(if v { "true" } else { "false" });
    }

    pub fn null(&mut self) {
        self.sep();
        self.buf.push_str("null");
    }

    /// Already-serialised JSON, copied verbatim as one value.
    pub fn raw(&mut self, json: &str) {
        self.sep();
        self.buf.push_str(json);
    }

    /// One already-serialised JSON value, appended by `f`.
    pub fn raw_with(&mut self, f: impl FnOnce(&mut String)) {
        self.sep();
        f(&mut self.buf);
    }
}

fn needs_escape(b: u8) -> bool {
    b < 0x20 || b == b'"' || b == b'\\'
}

fn escape_char(out: &mut String, c: char) {
    match c {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        '\u{8}' => out.push_str("\\b"),
        '\u{c}' => out.push_str("\\f"),
        c if (c as u32) < 0x20 => {
            let _ = write!(out, "\\u{:04x}", c as u32);
        }
        c => out.push(c),
    }
}

/// The index of the first byte of `b` that [`needs_escape`], eight bytes
/// at a time.
fn first_escape(b: &[u8]) -> Option<usize> {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    // Exact per word: a byte below 0x20, or equal to `"` or `\`.
    let hit = |x: u64| {
        let below = x.wrapping_sub(ONES * 0x20) & !x;
        let q = x ^ (ONES * b'"' as u64);
        let bs = x ^ (ONES * b'\\' as u64);
        (below | (q.wrapping_sub(ONES) & !q) | (bs.wrapping_sub(ONES) & !bs)) & HIGH != 0
    };
    let mut i = 0;
    while i + 8 <= b.len() {
        let x = u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        if hit(x) {
            break;
        }
        i += 8;
    }
    b[i..].iter().position(|&c| needs_escape(c)).map(|k| i + k)
}

/// Appends `s` as a quoted, escaped JSON string.
pub fn escape_into(out: &mut String, s: &str) {
    let bytes = s.as_bytes();
    let Some(first) = first_escape(bytes) else {
        // SAFETY: `"` and the bytes of a `str` keep the buffer valid UTF-8.
        let v = unsafe { out.as_mut_vec() };
        v.reserve(bytes.len() + 2);
        v.push(b'"');
        v.extend_from_slice(bytes);
        v.push(b'"');
        return;
    };
    out.push('"');
    out.push_str(&s[..first]);
    let mut from = first;
    for (i, b) in bytes.iter().enumerate().skip(first) {
        if needs_escape(*b) {
            out.push_str(&s[from..i]);
            escape_char(out, *b as char);
            from = i + 1;
        }
    }
    out.push_str(&s[from..]);
    out.push('"');
}
