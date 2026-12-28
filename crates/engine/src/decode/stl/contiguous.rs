//! `viz/stl/contiguous.ts`: `vector<T>`, `vector<bool>`, `deque<T>`,
//! `array<T, N>` and `string`. Each returns `false` where the TS decoder
//! returns `null` (the cell stays the raw struct, or the next kind tries).

use super::{
    addr_of, adopt_index, buffer, decode_raw, deep_copy_range, elements_for, find_member,
    find_pointer, has_container, index_id, index_str, js_parse_int, kids, member_target,
    set_container, sized_label, target_of, Info,
};
use crate::decode::{push_json_str, CellId, DecodeCx};
use crate::model::{CellRange, Kind, Raw};

/// The heap root decoded for block base `base` this step.
fn heap_root(cx: &DecodeCx, base: u64) -> Option<CellId> {
    cx.st.heap_ix.get(&base).map(|h| h.0)
}

/// Rebases `r` (renamed `[i]`) under container `at`, in place; a deep copy
/// first when `copy` (a buffer another container already inlined).
fn adopt_range(cx: &mut DecodeCx, at: CellId, r: CellRange, copy: bool, rename: bool) -> CellRange {
    let r = if copy {
        deep_copy_range(cx.arena, r)
    } else {
        r
    };
    let pid = cx.arena.cell(at).id;
    for j in 0..r.len {
        adopt_index(cx, r.start + j, pid, j as usize, rename);
    }
    r
}

/// Copies the cells `ids` into a new range and adopts them as `[i]`.
fn adopt_cells(cx: &mut DecodeCx, at: CellId, ids: &[CellId], copy: &[bool]) -> CellRange {
    // Inside a heap value, the raw chunk elements (see `elements_for`).
    let raw = !cx.st.shown
        && cx.source == crate::model::Source::Heap
        && ids
            .iter()
            .any(|&k| has_container(cx.arena, CellRange { start: k, len: 1 }));
    let r = cx.arena.alloc(ids.len() as u32);
    let mut ib = [0u8; 24];
    for (j, &src) in ids.iter().enumerate() {
        let typed = raw
            .then(|| addr_of(cx.arena, src))
            .flatten()
            .and_then(|x| Some((x, cx.mem.allocation_at(x)?.base)))
            .and_then(|(x, b)| Some((x, cx.st.heap_ix.get(&b)?.1)));
        if let Some((x, t)) = typed {
            let nm = crate::decode::index_name(j as u64, &mut ib);
            decode_raw(cx, r.start + j as u32, x, t, nm);
        } else if copy[j] {
            super::deep_copy_into(cx.arena, r.start + j as u32, src);
        } else {
            let c = *cx.arena.cell(src);
            *cx.arena.cell_mut(r.start + j as u32) = c;
        }
    }
    let pid = cx.arena.cell(at).id;
    for j in 0..r.len {
        adopt_index(cx, r.start + j, pid, j as usize, true);
    }
    r
}

// ---------------------------------------------------------------- vector --

/// `vectorSize`: `(finish - start) / stride` when the buffer has two
/// elements to take the stride from and the result fits, else 0 for an
/// empty range, else the buffer's length.
fn vector_size(cx: &DecodeCx, start: Option<u64>, finish: Option<u64>, buf: CellRange) -> u32 {
    let a = &*cx.arena;
    if let (Some(s), Some(f)) = (start, finish) {
        if buf.len >= 2 {
            if let (Some(e0), Some(e1)) = (addr_of(a, buf.start), addr_of(a, buf.start + 1)) {
                if e1 > e0 {
                    let size = ((f as f64 - s as f64) / (e1 - e0) as f64 + 0.5).floor();
                    if size >= 0.0 && size <= buf.len as f64 {
                        return size as u32;
                    }
                }
            }
        }
        if f == s {
            return 0;
        }
    }
    buf.len
}

pub fn vector(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    // The member's presence, not its value, makes a vector: an empty
    // vector's null `_M_start` is a scalar.
    if find_member(cx.arena, at, "_M_start").is_none() {
        return false;
    }
    let start = find_pointer(cx.arena, at, "_M_start");
    let buf = start.and_then(|s| buffer(cx, inf, "_M_start", s));
    let Some((s, buf)) = start.zip(buf) else {
        let dv = sized_label(cx, "vector", inf.elem, 0);
        set_container(
            cx,
            at,
            "vector",
            CellRange::default(),
            Some(0),
            Some(inf.elem),
            dv,
        );
        return true;
    };
    let fresh = cx.st.consumed.insert(s);
    let finish = find_pointer(cx.arena, at, "_M_finish");
    cx.arena.cell_mut(at).sequence_end = finish.unwrap_or_default();
    let elems = kids(cx.arena, buf);
    let size = vector_size(cx, start, finish, elems);
    let (r, raw) = elements_for(
        cx,
        s,
        CellRange {
            start: elems.start,
            len: size,
        },
    );
    let r = adopt_range(cx, at, r, !fresh && !raw, false);
    let dv = sized_label(cx, "vector", inf.elem, size as u64);
    set_container(cx, at, "vector", r, Some(size), Some(inf.elem), dv);
    true
}

// ---------------------------------------------------------- vector<bool> --

/// `intMember`: `parseInt(displayValue, 10)` of a member.
fn int_member(cx: &DecodeCx, i: CellId, name: &str) -> Option<f64> {
    let m = find_member(cx.arena, i, name)?;
    js_parse_int(cx.arena.get(cx.arena.cell(m).display_value))
}

/// A valid bit is independent of undefined neighbours in the same byte.
fn packed_bool(data: u64, valid: u64, bit: u32) -> Option<bool> {
    let mask = 1u64 << bit;
    (valid & mask != 0).then_some(data & mask != 0)
}

pub fn vector_bool(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let a = &*cx.arena;
    let (Some(si), Some(fi)) = (
        find_member(a, at, "_M_start"),
        find_member(a, at, "_M_finish"),
    ) else {
        return false;
    };
    let (Some(so), Some(fo)) = (
        int_member(cx, si, "_M_offset"),
        int_member(cx, fi, "_M_offset"),
    ) else {
        return false;
    };
    if !(0.0..64.0).contains(&so) || !(0.0..64.0).contains(&fo) {
        return false;
    }
    let bool_s = cx.arena.intern("bool");
    let empty = |cx: &mut DecodeCx| {
        let dv = cx.arena.intern("vector<bool> \u{b7} 0");
        set_container(
            cx,
            at,
            "vector",
            CellRange::default(),
            Some(0),
            Some(bool_s),
            dv,
        );
        true
    };
    let (sp, fp) = (
        find_pointer(cx.arena, si, "_M_p"),
        find_pointer(cx.arena, fi, "_M_p"),
    );
    let (Some(s), Some(f)) = (sp, fp) else {
        return if so == 0.0 && fo == 0.0 {
            empty(cx)
        } else {
            false
        };
    };
    let size = (f as f64 - s as f64) * 8.0 + fo - so;
    if size < 0.0 {
        return false;
    }
    if size == 0.0 {
        return empty(cx);
    }
    let Some(buf) = buffer(cx, inf, "_M_p", s) else {
        return false;
    };
    let words = kids(cx.arena, buf);
    let eos = find_pointer(cx.arena, at, "_M_end_of_storage");
    let cap_bits = eos.filter(|&e| e >= s).map(|e| (e - s) as f64 * 8.0);
    let nw = words.len as f64;
    if words.len > 0 && so + size > nw * 64.0 {
        return false;
    }
    if match cap_bits {
        Some(c) => so + size > c,
        None => words.len == 0,
    } {
        return false;
    }
    let n = size as u32;
    let r = cx.arena.alloc(n);
    let (pid, source) = {
        let c = cx.arena.cell(at);
        (c.id, c.source)
    };
    let (t_s, f_s, q_s) = (
        cx.arena.intern("true"),
        cx.arena.intern("false"),
        cx.arena.intern("?"),
    );
    // Read each libstdc++ word once. A scalar's display string has already
    // lost low bits above 2^53. The log preserves both data and validity.
    let mut data = 0;
    let mut valid = 0;
    for i in 0..n {
        let b = so as u64 + i as u64;
        let bit = (b % 64) as u32;
        if i == 0 || bit == 0 {
            let w = b / 64;
            valid = 0;
            if w < u64::from(words.len) {
                let mut bytes = [0; 8];
                let Some(addr) = s.checked_add(w * 8) else {
                    return false;
                };
                cx.mem.read(addr, &mut bytes);
                data = u64::from_le_bytes(bytes);
                cx.mem.read_vbits(addr, &mut bytes);
                valid = u64::from_le_bytes(bytes);
            }
        }
        let set = packed_bool(data, valid, bit);
        let name = index_str(cx.arena, i as usize);
        let id = index_id(cx, pid, i as usize);
        let c = cx.arena.cell_mut(r.start + i);
        *c = crate::model::Cell {
            id,
            name,
            source,
            kind: Kind::Scalar,
            address: None,
            ty: Some(bool_s),
            display_value: match set {
                None => q_s,
                Some(true) => t_s,
                Some(false) => f_s,
            },
            raw: set.map_or(Raw::Null, Raw::Bool),
            ..Default::default()
        };
    }
    if let Some(b) = addr_of(cx.arena, buf) {
        cx.st.consumed.insert(b);
    }
    let dv = sized_label(cx, "vector", bool_s, n as u64);
    set_container(cx, at, "vector", r, Some(n), Some(bool_s), dv);
    true
}

// ----------------------------------------------------------------- deque --

pub fn deque(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let a = &*cx.arena;
    let (Some(si), Some(fi)) = (
        find_member(a, at, "_M_start"),
        find_member(a, at, "_M_finish"),
    ) else {
        return false;
    };
    let p = |n: &str, i: CellId| find_pointer(a, i, n);
    let (Some(s_cur), Some(s_first), Some(s_last), Some(s_node)) = (
        p("_M_cur", si),
        p("_M_first", si),
        p("_M_last", si),
        p("_M_node", si),
    ) else {
        return false;
    };
    let (Some(f_cur), Some(f_first), Some(f_node)) =
        (p("_M_cur", fi), p("_M_first", fi), p("_M_node", fi))
    else {
        return false;
    };
    let map_addr = find_pointer(a, at, "_M_map");
    let map_arr = map_addr.and_then(|m| buffer(cx, inf, "_M_map", m));
    // In a frame decoded from another step, chunks are claimed here too.
    let chunk_t = if cx.collects_heap() {
        None
    } else {
        member_target(cx.model, inf.ty, "_M_map")
            .and_then(|t| crate::decode::pointer::target_of(cx.model, t))
    };
    let chunk = |cx: &mut DecodeCx, addr: u64| {
        heap_root(cx, addr).or_else(|| chunk_t.and_then(|t| cx.heap_for_inline(addr, Some(t))))
    };
    let empty = s_cur == f_cur && s_node == f_node;

    // Reused across values (`Scratch`): no per-deque allocation once warm.
    let mut picked = std::mem::take(&mut cx.st.stl_ids);
    let mut copy = std::mem::take(&mut cx.st.stl_flags);
    let mut mid = std::mem::take(&mut cx.st.stl_slots);
    picked.clear();
    copy.clear();
    // Elements of chunk `c` with addresses in `[lo, hi)` (all when None).
    let mut take = |cx: &mut DecodeCx, c: CellId, range: Option<(u64, u64)>| {
        let fresh = addr_of(cx.arena, c).is_none_or(|b| cx.st.consumed.insert(b));
        let ch = kids(cx.arena, c);
        for k in ch.start..ch.start + ch.len {
            let ok = match range {
                None => true,
                Some((lo, hi)) => addr_of(cx.arena, k).is_some_and(|x| x >= lo && x < hi),
            };
            if ok {
                picked.push(k);
                copy.push(!fresh);
            }
        }
    };
    let mut missing = false;
    if s_node == f_node {
        match chunk(cx, s_first) {
            None if !empty => missing = true,
            None => {}
            Some(c) => take(cx, c, Some((s_cur, f_cur))),
        }
    } else {
        if let Some(c) = chunk(cx, s_first) {
            take(cx, c, Some((s_cur, s_last)));
        }
        // Middle chunks: the map slots strictly between the two nodes that
        // the map snapshot holds, in address order.
        if let Some(m) = map_arr {
            let slots = kids(cx.arena, m);
            mid.clear();
            mid.extend(
                (slots.start..slots.start + slots.len)
                    .filter_map(|k| addr_of(cx.arena, k).map(|x| (x, k)))
                    .filter(|&(x, _)| x > s_node && x < f_node),
            );
            mid.sort_by_key(|&(x, _)| x);
            for &(x, _) in mid.iter() {
                // `chunkForSlotAddr`: the first slot at that address.
                let slot = (slots.start..slots.start + slots.len)
                    .find(|&k| addr_of(cx.arena, k) == Some(x));
                let found = slot
                    .and_then(|k| target_of(cx.arena, k))
                    .and_then(|t| chunk(cx, t));
                if let Some(c) = found {
                    take(cx, c, None);
                }
            }
        }
        if let Some(c) = chunk(cx, f_first) {
            take(cx, c, Some((f_first, f_cur)));
        }
    }
    if !missing {
        if let Some(m) = map_addr {
            cx.st.consumed.insert(m);
        }
    }
    let r =
        (!missing && (!picked.is_empty() || empty)).then(|| adopt_cells(cx, at, &picked, &copy));
    cx.st.stl_ids = picked;
    cx.st.stl_flags = copy;
    cx.st.stl_slots = mid;
    let Some(r) = r else {
        return false;
    };
    cx.arena.cell_mut(at).sequence_end = f_cur;
    let dv = sized_label(cx, "deque", inf.elem, r.len as u64);
    set_container(cx, at, "deque", r, Some(r.len), Some(inf.elem), dv);
    true
}

// ----------------------------------------------------------------- array --

pub fn array(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let elems = find_member(cx.arena, at, "_M_elems").map(|e| {
        cx.arena.cell_mut(at).sequence_end = cx.arena.cell(e).sequence_end;
        kids(cx.arena, e)
    });
    let Some(r) = elems.filter(|r| r.len > 0) else {
        return false;
    };
    let r = adopt_range(cx, at, r, false, true);
    let dv = sized_label(cx, "array", inf.elem, r.len as u64);
    set_container(cx, at, "array", r, Some(r.len), Some(inf.elem), dv);
    true
}

// ---------------------------------------------------------------- string --

/// `rawCharCode`: the number in a `["C_DATA", addr, type, n]` raw value. A
/// byte past ASCII is negative where `char` is signed: the text is the same.
fn raw_char_code(cx: &DecodeCx, i: CellId) -> Option<f64> {
    let Raw::Json(s) = cx.arena.cell(i).raw else {
        return None;
    };
    let t = cx.arena.get(s);
    if !t.starts_with("[\"C_DATA\"") {
        return None;
    }
    let body = t.strip_suffix(']')?;
    let last = &body[body.rfind(',')? + 1..];
    let b = last.as_bytes();
    if b.is_empty() || !(b[0] == b'-' || b[0].is_ascii_digit()) {
        return None;
    }
    last.parse()
        .ok()
        .map(|n: f64| if n < 0.0 { n + 256.0 } else { n })
}

/// `String.fromCharCode(n)`: ToUint16, one UTF-16 unit.
fn from_char_code(n: f64) -> char {
    let u = if n.is_finite() {
        (n.trunc() as i64).rem_euclid(65536) as u32
    } else {
        0
    };
    char::from_u32(u).unwrap_or('\u{fffd}')
}

pub fn string(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let Some(pm) = find_member(cx.arena, at, "_M_p") else {
        return false;
    };
    let char_s = cx.arena.intern("char");
    let Some(p) = target_of(cx.arena, pm) else {
        let dv = cx.arena.intern("string \u{b7} ?");
        set_container(
            cx,
            at,
            "string",
            CellRange::default(),
            Some(0),
            Some(char_s),
            dv,
        );
        return true;
    };
    // The heap buffer holding `_M_p` (it may start before it).
    let mut slice = CellRange::default();
    let mut buf_addr = None;
    // A frame decoded from another step claims its buffer here
    // (`buffer`).
    let root = cx
        .mem
        .allocation_at(p)
        .and_then(|a| heap_root(cx, a.base))
        .or_else(|| buffer(cx, inf, "_M_p", p));
    if let Some(root) = root {
        let ch = kids(cx.arena, root);
        if let Some(k) = (ch.start..ch.start + ch.len).find(|&k| addr_of(cx.arena, k) == Some(p)) {
            slice = CellRange {
                start: k,
                len: ch.start + ch.len - k,
            };
            buf_addr = addr_of(cx.arena, root);
        }
    }
    // SSO: `_M_p` points into the object's own `_M_local_buf`.
    if slice.len == 0 {
        if let Some(l) = find_member(cx.arena, at, "_M_local_buf") {
            slice = kids(cx.arena, l);
        }
    }
    // Chars up to the terminator or the first non-number.
    let mut text = std::mem::take(&mut cx.st.tmp);
    text.clear();
    let mut n = 0u32;
    for k in slice.start..slice.start + slice.len {
        match raw_char_code(cx, k) {
            Some(c) if c != 0.0 => text.push(from_char_code(c)),
            _ => break,
        }
        n += 1;
    }
    let (pid, source) = {
        let c = cx.arena.cell(at);
        (c.id, c.source)
    };
    let mk = cx.arena.mark();
    cx.arena.push(&text);
    let chars = cx.arena.since(mk);
    let r = cx.arena.alloc(n);
    let mut off = 0u32;
    for (i, ch) in text.chars().enumerate() {
        let i = i as u32;
        let src = *cx.arena.cell(slice.start + i);
        let len = ch.len_utf8() as u32;
        let dv = chars.sub(off, len);
        off += len;
        let name = index_str(cx.arena, i as usize);
        // Not `child_id`: `cx.st.tmp` holds `text` here.
        let id = index_id(cx, pid, i as usize);
        *cx.arena.cell_mut(r.start + i) = crate::model::Cell {
            id,
            name,
            source,
            kind: Kind::Scalar,
            address: src.address,
            type_id: src.type_id,
            ty: Some(char_s),
            display_value: dv,
            raw: match src.raw {
                Raw::Absent | Raw::Null => Raw::Str(dv),
                r => r,
            },
            ..Default::default()
        };
    }
    let mk = cx.arena.mark();
    push_json_str(cx.arena.text_mut(), &text);
    let dv = cx.arena.since(mk);
    cx.st.tmp = text;
    if let Some(b) = buf_addr {
        cx.st.consumed.insert(b);
    }
    set_container(cx, at, "string", r, Some(n), Some(char_s), dv);
    cx.arena.cell_mut(at).sequence_end = p + u64::from(n);
    true
}

#[cfg(test)]
mod tests {
    use super::packed_bool;

    #[test]
    fn packed_bools_use_each_bits_validity() {
        let data = (1u64 << 63) | 0b101;
        let valid = (1u64 << 63) | 0b011;
        assert_eq!(packed_bool(data, valid, 0), Some(true));
        assert_eq!(packed_bool(data, valid, 1), Some(false));
        assert_eq!(packed_bool(data, valid, 2), None);
        assert_eq!(packed_bool(data, valid, 63), Some(true));
    }
}
