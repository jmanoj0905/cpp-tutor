//! Where a program's output wraps, kept as the output grows, so the stdout
//! pane shapes only the rows in view. Used once the output is too big to
//! lay out whole (see [`BIG`]).
//!
//! Wrapping is by columns of the monospace font: a row takes characters
//! until the next one would not fit. Being greedy, the rows of a prefix are
//! the rows of the whole, so one index over the longest output seen serves
//! every step.

use std::{borrow::Cow, ops::Range};

/// Output longer than this is laid out by rows in view.
pub const BIG: usize = 64 * 1024;

/// An output read in pieces, so that a big one is never copied whole.
/// Offsets are bytes of its UTF-8 text.
pub trait OutputText {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The text of these bytes, less a character cut at either end.
    fn range(&self, bytes: Range<usize>) -> Cow<'_, str>;
}
impl OutputText for &str {
    fn len(&self) -> usize {
        str::len(self)
    }
    fn range(&self, bytes: Range<usize>) -> Cow<'_, str> {
        let start = self.ceil_char_boundary(bytes.start);
        let end = self.floor_char_boundary(bytes.end);
        Cow::Borrowed(self.get(start..end).unwrap_or_default())
    }
}
/// A step's output; a small one is read once.
pub struct StepOutput<'a> {
    session: &'a engine::Session,
    step: usize,
    len: usize,
    small: Option<Cow<'a, str>>,
}
impl<'a> StepOutput<'a> {
    pub fn new(session: &'a engine::Session, step: usize) -> Self {
        let len = session.output_len(step);
        Self {
            session,
            step,
            len,
            small: (len <= BIG).then(|| session.output_range(step, 0..len)),
        }
    }
}
impl OutputText for StepOutput<'_> {
    fn len(&self) -> usize {
        self.len
    }
    fn range(&self, bytes: Range<usize>) -> Cow<'_, str> {
        match &self.small {
            Some(s) => Cow::Borrowed(s.get(bytes).unwrap_or_default()),
            None => self.session.output_range(self.step, bytes),
        }
    }
}

/// How much text is read at a time while indexing.
const PIECE: usize = 1 << 20;

#[derive(Default)]
pub struct OutputRows {
    cols: usize,
    /// Byte offset of each row's first character. Row 0 always starts at 0.
    starts: Vec<u32>,
    /// How much of the output is indexed, and the columns its last row uses.
    len: usize,
    col: usize,
}

/// Columns a character takes. The font has one advance; characters it
/// borrows from another font (CJK, emoji) are about twice as wide.
fn width(c: char) -> usize {
    1 + usize::from(c >= '\u{1100}')
}

impl OutputRows {
    /// Indexes `text` at `cols` columns. `text` must extend, or be a prefix
    /// of, what this index has seen; use a new index for another run.
    pub fn cover(&mut self, text: &dyn OutputText, cols: usize) {
        let cols = cols.max(2);
        if cols != self.cols {
            *self = Self {
                cols,
                ..Self::default()
            };
        }
        if self.starts.is_empty() {
            self.starts.push(0)
        }
        while self.len < text.len() {
            let piece = text.range(self.len..text.len().min(self.len + PIECE));
            if piece.is_empty() {
                return;
            }
            self.add(&piece)
        }
    }
    fn add(&mut self, new: &str) {
        for (i, c) in new.char_indices() {
            let at = self.len + i;
            if c == '\n' {
                self.starts.push(at as u32 + 1);
                self.col = 0;
                continue;
            }
            let w = width(c);
            if self.col + w > self.cols {
                self.starts.push(at as u32);
                self.col = 0;
            }
            self.col += w;
        }
        self.len += new.len();
    }

    /// Rows the first `len` bytes take. A final newline adds none.
    pub fn count(&self, len: usize) -> usize {
        self.starts.partition_point(|&s| (s as usize) < len)
    }

    /// The bytes of rows `from..to` of the first `len` bytes.
    pub fn bytes(&self, from: usize, to: usize, len: usize) -> std::ops::Range<usize> {
        let at = |row: usize| self.starts.get(row).map_or(len, |&s| (s as usize).min(len));
        at(from)..at(to)
    }

    /// Rows `from..to` of `text`, one line each.
    pub fn rows(&self, text: &dyn OutputText, from: usize, to: usize) -> String {
        let mut out = String::new();
        for row in from..to {
            if row > from {
                out.push('\n')
            }
            let line = text.range(self.bytes(row, row + 1, text.len()));
            out.push_str(line.strip_suffix('\n').unwrap_or(&line));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str, cols: usize) -> Vec<String> {
        let mut r = OutputRows::default();
        r.cover(&text, cols);
        (0..r.count(text.len()))
            .map(|i| r.rows(&text, i, i + 1))
            .collect()
    }

    #[test]
    fn wraps_like_a_terminal() {
        assert_eq!(all("ab\n\ncdefg\n", 3), ["ab", "", "cde", "fg"]);
        assert_eq!(all("abc\ndef", 3), ["abc", "def"], "an exact fit");
        assert_eq!(all("a漢字b", 3), ["a漢", "字b"]);
        assert_eq!(all("", 3), [""; 0]);
        assert_eq!(all("\n", 3), [""]);
    }

    #[test]
    fn growing_in_pieces_equals_the_whole_and_any_prefix() {
        let text = "αβγδ ε\nlonger line here\n\n漢字漢字\nend";
        let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let mut grown = OutputRows::default();
        for (k, &end) in ends.iter().enumerate() {
            grown.cover(&&text[..end], 5);
            // Going back a step asks about a shorter prefix.
            grown.cover(&&text[..ends[k / 2]], 5);
            let mut fresh = OutputRows::default();
            fresh.cover(&&text[..end], 5);
            assert_eq!(grown.count(end), fresh.count(end), "{end}");
            let n = fresh.count(end);
            assert_eq!(
                grown.rows(&&text[..end], 0, n),
                fresh.rows(&&text[..end], 0, n)
            );
        }
        // A new width starts over.
        grown.cover(&text, 80);
        assert_eq!(grown.count(text.len()), 5);
    }
}
