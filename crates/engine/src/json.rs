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
        self.buf.push(':');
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

/// Appends `s` as a quoted, escaped JSON string.
pub fn escape_into(out: &mut String, s: &str) {
    out.push('"');
    let mut from = 0;
    for (i, b) in s.bytes().enumerate() {
        if needs_escape(b) {
            out.push_str(&s[from..i]);
            escape_char(out, b as char);
            from = i + 1;
        }
    }
    out.push_str(&s[from..]);
    out.push('"');
}
