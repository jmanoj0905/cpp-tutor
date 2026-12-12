//! Cell ids, built exactly as `memoryModel.ts` builds them, written into a
//! reused buffer.
//!
//! - `toCellId(source, prefix, name)` = `${source}-${prefix}-${name}` with
//!   every run of characters outside `[a-zA-Z0-9_-]` replaced by one `-`
//! - `childPrefix(prefix, name)` = `${prefix}-${name}` (unsanitised)

use super::Source;

fn id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Appends `s` with every run of non-id characters collapsed to one `-`.
/// `in_run` carries a run across calls, since the TS regex runs over the
/// concatenated string.
fn push_sanitised(out: &mut String, s: &str, in_run: &mut bool) {
    for c in s.chars() {
        if id_char(c) {
            out.push(c);
            *in_run = false;
        } else if !*in_run {
            out.push('-');
            *in_run = true;
        }
    }
}

/// Appends `toCellId(source, prefix, name)` to `out`.
pub fn write_cell_id(out: &mut String, source: Source, prefix: &str, name: &str) {
    let mut run = false;
    push_sanitised(out, source.as_str(), &mut run);
    push_sanitised(out, "-", &mut run);
    push_sanitised(out, prefix, &mut run);
    push_sanitised(out, "-", &mut run);
    push_sanitised(out, name, &mut run);
}

/// Appends `childPrefix(prefix, name)` to `out`.
pub fn write_child_prefix(out: &mut String, prefix: &str, name: &str) {
    out.push_str(prefix);
    out.push('-');
    out.push_str(name);
}

/// Appends `s` sanitised as one part of an id: `toCellId`'s parts are
/// joined by `-`, an id character, so no run of other characters crosses a
/// join and each part can be sanitised alone (and cached). Works on bytes:
/// every byte of a non-ASCII character is a non-id byte, so a multi-byte
/// character collapses into its run exactly as the character would.
pub fn push_sanitised_part(out: &mut String, s: &str) {
    let ok = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let bytes = s.as_bytes();
    // `[123]` (array and container children): `-123-`.
    if let [b'[', mid @ .., b']'] = bytes {
        if !mid.is_empty() && mid.iter().all(u8::is_ascii_digit) {
            out.push('-');
            out.push_str(&s[1..s.len() - 1]);
            out.push('-');
            return;
        }
    }
    let Some(first) = bytes.iter().position(|&b| !ok(b)) else {
        out.push_str(s);
        return;
    };
    out.push_str(&s[..first]);
    let mut run = false;
    for &b in &bytes[first..] {
        if ok(b) {
            out.push(b as char);
            run = false;
        } else if !run {
            out.push('-');
            run = true;
        }
    }
}
