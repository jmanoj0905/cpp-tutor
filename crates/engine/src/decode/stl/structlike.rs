//! The value containers of `viz/stl/structLike.ts`: `pair`, `tuple` and
//! `bitset` (its smart pointers are in [`super::pointerlike`]).

use super::{
    addr_of, adopt, deep_copy_into, find_member, index_id, index_str, js_parse_int, kids,
    set_container, Info,
};
use crate::decode::{CellId, DecodeCx};
use crate::model::{Cell, CellRange, Kind, Raw};
use smallvec::SmallVec;

/// Copies `items` into a new range (a deep copy for the container cell
/// itself, which `findMember` can return) and adopts them as `names`.
fn adopt_items(
    cx: &mut DecodeCx,
    at: CellId,
    items: &[CellId],
    names: &[Option<&str>],
) -> CellRange {
    let r = cx.arena.alloc(items.len() as u32);
    for (j, &src) in items.iter().enumerate() {
        let dst = r.start + j as u32;
        if src == at {
            deep_copy_into(cx.arena, dst, src);
        } else {
            let c = *cx.arena.cell(src);
            *cx.arena.cell_mut(dst) = c;
        }
    }
    let pid = cx.arena.cell(at).id;
    for (j, nm) in names.iter().enumerate() {
        let name = match nm {
            Some(s) => cx.arena.intern(s),
            None => index_str(cx.arena, j),
        };
        adopt(cx, r.start + j as u32, pid, Some(name), j);
    }
    r
}

/// `(a, b, …)` of the items' display values (read before any change).
fn tuple_label(cx: &mut DecodeCx, items: &[crate::model::Str]) -> crate::model::Str {
    let mk = cx.arena.mark();
    cx.arena.push("(");
    for (j, &d) in items.iter().enumerate() {
        if j > 0 {
            cx.arena.push(", ");
        }
        cx.arena.push_copy(d);
    }
    cx.arena.push(")");
    cx.arena.since(mk)
}

pub fn pair(cx: &mut DecodeCx, at: CellId) -> bool {
    let a = &*cx.arena;
    let own = |name: &str| {
        if cx.st.shown {
            // Its values can have a `first` and a `second` of their own.
            let ch = kids(a, at);
            (ch.start..ch.start + ch.len).find(|&k| a.get(a.cell(k).name) == name)
        } else {
            find_member(a, at, name)
        }
    };
    let (Some(f), Some(s)) = (own("first"), own("second")) else {
        return false;
    };
    let dvs = [a.cell(f).display_value, a.cell(s).display_value];
    let r = adopt_items(cx, at, &[f, s], &[Some("first"), Some("second")]);
    let dv = tuple_label(cx, &dvs);
    let ty = cx.arena.cell(at).element_type;
    set_container(cx, at, "pair", r, None, ty, dv);
    true
}

/// `headElements`: each `_Head_base<I, …>`'s `_M_head_impl`, in `I` order
/// (libstdc++ lays a tuple out in reverse); `visit` does not descend into a
/// `_Head_base`.
fn heads(cx: &DecodeCx, i: CellId, out: &mut SmallVec<[(u64, CellId); 8]>) {
    let a = &*cx.arena;
    let c = a.cell(i);
    if let Some(t) = c.ty {
        let t = a.get(t);
        let t = t.strip_prefix("std::").unwrap_or(t);
        if let Some(rest) = t.strip_prefix("_Head_base<") {
            let rest = rest.trim_start();
            let n = rest.bytes().take_while(u8::is_ascii_digit).count();
            if n > 0 {
                let ch = kids(a, i);
                if let Some(h) =
                    (ch.start..ch.start + ch.len).find(|&k| a.get(a.cell(k).name) == "_M_head_impl")
                {
                    out.push((rest[..n].parse().unwrap_or(u64::MAX), h));
                }
                return;
            }
        }
    }
    let ch = kids(a, i);
    for k in ch.start..ch.start + ch.len {
        heads(cx, k, out);
    }
}

/// `leaves`: the scalar cells without children under `i`, in order.
fn leaves(cx: &DecodeCx, i: CellId, out: &mut SmallVec<[(u64, CellId); 8]>) {
    let a = &*cx.arena;
    let ch = kids(a, i);
    for k in ch.start..ch.start + ch.len {
        if kids(a, k).len == 0 {
            if a.cell(k).kind == Kind::Scalar {
                out.push((0, k));
            }
        } else {
            leaves(cx, k, out);
        }
    }
}

pub fn tuple(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let mut items: SmallVec<[(u64, CellId); 8]> = SmallVec::new();
    heads(cx, at, &mut items);
    if items.is_empty() {
        leaves(cx, at, &mut items);
    } else {
        items.sort_by_key(|&(i, _)| i);
    }
    if items.is_empty() || (inf.arity > 0 && (items.len() as u32) < inf.arity) {
        return false;
    }
    let ids: SmallVec<[CellId; 8]> = items.iter().map(|&(_, k)| k).collect();
    let dvs: SmallVec<[crate::model::Str; 8]> = ids
        .iter()
        .map(|&k| cx.arena.cell(k).display_value)
        .collect();
    let names: SmallVec<[Option<&str>; 8]> = ids.iter().map(|_| None).collect();
    let r = adopt_items(cx, at, &ids, &names);
    let dv = tuple_label(cx, &dvs);
    let ty = cx.arena.cell(at).element_type;
    set_container(cx, at, "tuple", r, Some(r.len), ty, dv);
    true
}

/// `Number.prototype.toString(2)` of an integer-valued double.
fn binary(v: f64, out: &mut String) {
    if v < 0.0 {
        out.push('-');
    }
    let u = v.abs().min(u128::MAX as f64) as u128;
    if u == 0 {
        out.push('0');
        return;
    }
    let n = 128 - u.leading_zeros();
    for k in (0..n).rev() {
        out.push(if (u >> k) & 1 == 1 { '1' } else { '0' });
    }
}

/// The most bits shown one by one.
const MAX_BITS: usize = 4096;

/// [`bitset`] for the memory view: any width, and `[i]` is the program's
/// `bs[i]`, the lowest bit first. The value reads as the program prints it.
fn bitset_shown(cx: &mut DecodeCx, at: CellId, n: usize) -> bool {
    use crate::memory::Access;
    let word = find_member(cx.arena, at, "_M_w");
    let Some(base) = word.and_then(|w| addr_of(cx.arena, w)) else {
        return false;
    };
    let mut words = [0u64; MAX_BITS / 64];
    let words = &mut words[..n.div_ceil(64)];
    for (k, w) in words.iter_mut().enumerate() {
        let mut b = [0; 8];
        match cx.mem.read(base + k as u64 * 8, &mut b) {
            Access::Ok => *w = u64::from_le_bytes(b),
            _ => return false,
        }
    }
    let bit = |i: usize| words[i / 64] >> (i % 64) & 1 == 1;
    let mk = cx.arena.mark();
    for i in (0..n).rev() {
        cx.arena.push(if bit(i) { "1" } else { "0" });
    }
    let bits = cx.arena.since(mk);
    let (pid, source) = {
        let c = cx.arena.cell(at);
        (c.id, c.source)
    };
    let bit_s = cx.arena.intern("bit");
    let r = cx.arena.alloc(n as u32);
    for i in 0..n {
        let d = bits.sub((n - 1 - i) as u32, 1);
        let name = index_str(cx.arena, i);
        let id = index_id(cx, pid, i);
        *cx.arena.cell_mut(r.start + i as u32) = Cell {
            id,
            name,
            source,
            kind: Kind::Scalar,
            ty: Some(bit_s),
            display_value: d,
            raw: Raw::Str(d),
            ..Default::default()
        };
    }
    set_container(cx, at, "bitset", r, Some(r.len), Some(bit_s), bits);
    true
}

pub fn bitset(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let n = inf.bits as usize;
    if n == 0 {
        return false;
    }
    if cx.st.shown && n <= MAX_BITS && bitset_shown(cx, at, n) {
        return true;
    }
    let Some(w) = find_member(cx.arena, at, "_M_w") else {
        return false;
    };
    let Some(raw) = js_parse_int(cx.arena.get(cx.arena.cell(w).display_value)) else {
        return false;
    };
    // `raw.toString(2).padStart(n, "0").slice(-n)`
    let mut b = std::mem::take(&mut cx.st.tmp);
    b.clear();
    binary(raw, &mut b);
    let pad = n.saturating_sub(b.len());
    let mk = cx.arena.mark();
    for _ in 0..pad {
        cx.arena.push("0");
    }
    cx.arena.push(&b[b.len().saturating_sub(n)..]);
    let bits = cx.arena.since(mk);
    cx.st.tmp = b;
    let (pid, source) = {
        let c = cx.arena.cell(at);
        (c.id, c.source)
    };
    let bit_s = cx.arena.intern("bit");
    let r = cx.arena.alloc(bits.len());
    for i in 0..bits.len() {
        let d = bits.sub(i, 1);
        let name = index_str(cx.arena, i as usize);
        let id = index_id(cx, pid, i as usize);
        *cx.arena.cell_mut(r.start + i) = Cell {
            id,
            name,
            source,
            kind: Kind::Scalar,
            address: None,
            ty: Some(bit_s),
            display_value: d,
            raw: Raw::Str(d),
            ..Default::default()
        };
    }
    set_container(cx, at, "bitset", r, Some(r.len), Some(bit_s), bits);
    true
}
