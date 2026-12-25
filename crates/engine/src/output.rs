//! Index raw stdout spans without keeping a second copy of their contents.
//! Each chunk ends at a safe UTF-8 boundary or at a visible row boundary,
//! where the original player deliberately decoded a partial character lossily.
use crate::{blocks::Blocks, Event, SessionRow, Trace};
use std::ops::Range;

const CHUNK: usize = 8192;

#[derive(Clone, Copy)]
struct Span {
    raw: u32,
    event: u32,
    end: u32,
}

#[derive(Default, Clone, Copy)]
struct End {
    raw: u32,
    text: u32,
    lines: u32,
}

#[derive(Default, Clone)]
pub(crate) struct Output {
    spans: Blocks<Span>,
    chunks: Blocks<End>,
    next_row: usize,
    next_raw: usize,
}

impl Output {
    pub fn extend(&mut self, t: &Trace, rows: &Blocks<SessionRow>) {
        let mut bytes = Vec::new();
        let mut total = self.end(self.chunks.len()).raw;
        for i in self.next_row..rows.len() {
            let row = &rows[i];
            if total == row.stdout_len {
                continue;
            }
            for raw in self.next_raw..=row.raw as usize {
                for (event, e) in t.events(raw).iter().enumerate() {
                    let Event::Stdout { fd: 1, bytes: data } = *e else {
                        continue;
                    };
                    if data.is_empty() {
                        continue;
                    }
                    total += data.len() as u32;
                    self.spans.push(Span {
                        raw: raw as u32,
                        event: event as u32,
                        end: total,
                    });
                    for part in data.chunks(CHUNK) {
                        bytes.extend_from_slice(part);
                        if bytes.len() > CHUNK {
                            let mut n = CHUNK;
                            while n > CHUNK - 3 && bytes[n] & 0xc0 == 0x80 {
                                n -= 1;
                            }
                            self.append(&bytes[..n]);
                            bytes.drain(..n);
                        }
                    }
                }
            }
            if !bytes.is_empty() {
                self.append(&bytes);
                bytes.clear();
            }
            self.next_raw = row.raw as usize + 1;
            debug_assert_eq!(total, row.stdout_len);
        }
        self.next_row = rows.len();
    }

    fn end(&self, n: usize) -> End {
        if n == 0 {
            End::default()
        } else {
            self.chunks[n - 1]
        }
    }
    fn append(&mut self, bytes: &[u8]) {
        let mut end = self.end(self.chunks.len());
        end.raw += bytes.len() as u32;
        end.text += String::from_utf8_lossy(bytes).len() as u32;
        end.lines += bytes.iter().filter(|&&c| c == b'\n').count() as u32;
        self.chunks.push(end);
    }

    fn row_end(&self, raw: u32) -> End {
        self.end(self.chunks.partition_point(|c| c.raw <= raw))
    }
    pub fn len(&self, raw: u32) -> usize {
        self.row_end(raw).text as usize
    }
    pub fn lines(&self, raw: u32) -> usize {
        1 + self.row_end(raw).lines as usize
    }

    fn chunk(&self, t: &Trace, k: usize, buf: &mut Vec<u8>) {
        buf.clear();
        let mut at = self.end(k).raw;
        let end = self.chunks[k].raw;
        let mut i = self.spans.partition_point(|s| s.end <= at);
        while at < end {
            let s = self.spans[i];
            let Event::Stdout { bytes, .. } = t.events(s.raw as usize)[s.event as usize] else {
                unreachable!()
            };
            let start = s.end - bytes.len() as u32;
            let to = s.end.min(end);
            buf.extend_from_slice(&bytes[(at - start) as usize..(to - start) as usize]);
            at = to;
            i += 1;
        }
    }

    pub fn line_start(&self, t: &Trace, raw: u32, line: usize) -> Option<usize> {
        if line == 0 {
            return Some(0);
        }
        if line >= self.lines(raw) {
            return None;
        }
        let k = self.chunks.partition_point(|c| (c.lines as usize) < line);
        let before = self.end(k);
        let mut bytes = Vec::new();
        self.chunk(t, k, &mut bytes);
        let (off, _) = String::from_utf8_lossy(&bytes)
            .match_indices('\n')
            .nth(line - before.lines as usize - 1)?;
        Some(before.text as usize + off + 1)
    }

    pub fn range(&self, t: &Trace, raw: u32, range: Range<usize>) -> String {
        let end = range.end.min(self.len(raw));
        if range.start >= end {
            return String::new();
        }
        let mut out = String::with_capacity(end - range.start);
        let mut buf = Vec::new();
        let mut k = self
            .chunks
            .partition_point(|c| c.text as usize <= range.start);
        let mut at = self.end(k).text as usize;
        while at < end {
            self.chunk(t, k, &mut buf);
            let text = String::from_utf8_lossy(&buf);
            let start = text.ceil_char_boundary(range.start.saturating_sub(at));
            let to = text.floor_char_boundary((end - at).min(text.len()));
            if start < to {
                out.push_str(&text[start..to]);
            }
            at += text.len();
            k += 1;
        }
        out
    }
}
